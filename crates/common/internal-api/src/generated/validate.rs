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
            "object_digests" => {
                refuse(!(x49.is_array()), at50, "not array")?;
                refuse(items_above(x49, 4096), at50, "more than 4096 items")?;
                refuse(!unique(x49), at50, "items repeat")?;
                for (i, x53) in x49.as_array().into_iter().flatten().enumerate() {
                    let at54 = &At::Index(at50, i);
                    check_origin_object_name(x53, at54)?;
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
    for (k55, x56) in v.as_object().into_iter().flatten() {
        let at57 = &At::Key(at, k55);
        match k55.as_str() {
            "outcome" => {
                check_archive_commit_outcome(x56, at57)?;
            }
            _ => {
                return at57.fail("unknown field");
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
    for (k58, x59) in v.as_object().into_iter().flatten() {
        let at60 = &At::Key(at, k58);
        match k58.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x59, at60)?;
            }
            "operation_id" => {
                let matched =
                    usize::from(check_operation_id(x59, at60).is_ok()) + usize::from(x59.is_null());
                refuse(
                    matched != 1,
                    at60,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenancy" => {
                check_tenancy(x59, at60)?;
            }
            "archive_attempt_id" => {
                check_operation_id(x59, at60)?;
            }
            "commit_not_after" => {
                refuse(!(is_integer(x59)), at60, "not integer")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x59, at60)?;
            }
            "artifact" => {
                check_archive_artifact(x59, at60)?;
            }
            "resume_mode" => {
                check_resume_mode(x59, at60)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x59, at60)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x59)), at60, "not integer")?;
            }
            _ => {
                return at60.fail("unknown field");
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
    for (k61, x62) in v.as_object().into_iter().flatten() {
        let at63 = &At::Key(at, k61);
        match k61.as_str() {
            "operation_id" => {
                check_operation_id(x62, at63)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x62, at63)?;
            }
            "failure" => {
                check_archive_failure(x62, at63)?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x62, at63).is_ok())
                    + usize::from(x62.is_null());
                refuse(
                    matched != 1,
                    at63,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x62.is_string()), at63, "not string")?;
                refuse(chars_above(x62, 4096), at63, "longer than 4096 characters")?;
            }
            _ => {
                return at63.fail("unknown field");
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
    for (k64, x65) in v.as_object().into_iter().flatten() {
        let at66 = &At::Key(at, k64);
        match k64.as_str() {
            "state" => {
                refuse(!(x65.is_string()), at66, "not string")?;
                refuse(
                    !(matches!(x65.as_str(), Some("archived"))),
                    at66,
                    "not a value of the enumeration",
                )?;
            }
            "sandbox_id" => {
                check_sandbox_id(x65, at66)?;
            }
            "tenant_id" => {
                check_tenant_id(x65, at66)?;
            }
            "tenancy" => {
                check_tenancy(x65, at66)?;
            }
            "artifact_id" => {
                check_artifact_id(x65, at66)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x65, at66)?;
            }
            "source" => {
                check_node_instance_key(x65, at66)?;
            }
            "reverted_owner" => {
                let matched = usize::from(check_node_instance_key(x65, at66).is_ok())
                    + usize::from(x65.is_null());
                refuse(
                    matched != 1,
                    at66,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x65, at66)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x65, at66)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x65)), at66, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x65)), at66, "not integer")?;
            }
            _ => {
                return at66.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archived_anchor_counts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenants"), at, "missing field tenants")?;
    for (k67, x68) in v.as_object().into_iter().flatten() {
        let at69 = &At::Key(at, k67);
        match k67.as_str() {
            "tenants" => {
                refuse(!(x68.is_array()), at69, "not array")?;
                for (i, x70) in x68.as_array().into_iter().flatten().enumerate() {
                    let at71 = &At::Index(at69, i);
                    check_tenant_archived_count(x70, at71)?;
                }
            }
            _ => {
                return at69.fail("unknown field");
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
    for (k72, x73) in v.as_object().into_iter().flatten() {
        let at74 = &At::Key(at, k72);
        match k72.as_str() {
            "kind" => {
                refuse(!(x73.is_string()), at74, "not string")?;
                refuse(
                    !(matches!(x73.as_str(), Some("archived"))),
                    at74,
                    "not a value of the enumeration",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x73, at74)?;
            }
            "tenancy" => {
                check_tenancy(x73, at74)?;
            }
            _ => {
                return at74.fail("unknown field");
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
    for (k75, x76) in v.as_object().into_iter().flatten() {
        let at77 = &At::Key(at, k75);
        match k75.as_str() {
            "name" => {
                refuse(!(x76.is_string()), at77, "not string")?;
                refuse(chars_below(x76, 1), at77, "shorter than 1 characters")?;
                refuse(chars_above(x76, 240), at77, "longer than 240 characters")?;
            }
            "digest" => {
                refuse(!(x76.is_string()), at77, "not string")?;
                refuse(!fits(&RE_1, x76), at77, "does not match ^[0-9a-f]{64}$")?;
            }
            "size" => {
                refuse(!(is_integer(x76)), at77, "not integer")?;
                refuse(below(x76, 0), at77, "below 0")?;
            }
            "media_type" => {
                refuse(!(x76.is_string()), at77, "not string")?;
                refuse(chars_below(x76, 1), at77, "shorter than 1 characters")?;
                refuse(chars_above(x76, 256), at77, "longer than 256 characters")?;
            }
            _ => {
                return at77.fail("unknown field");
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
    for (k78, x79) in v.as_object().into_iter().flatten() {
        let at80 = &At::Key(at, k78);
        match k78.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x79, at80)?;
            }
            "object_digests" => {
                refuse(!(x79.is_array()), at80, "not array")?;
                refuse(items_below(x79, 1), at80, "fewer than 1 items")?;
                refuse(items_above(x79, 4096), at80, "more than 4096 items")?;
                refuse(!unique(x79), at80, "items repeat")?;
                for (i, x81) in x79.as_array().into_iter().flatten().enumerate() {
                    let at82 = &At::Index(at80, i);
                    check_origin_object_name(x81, at82)?;
                }
            }
            _ => {
                return at80.fail("unknown field");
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
    for (k83, x84) in v.as_object().into_iter().flatten() {
        let at85 = &At::Key(at, k83);
        match k83.as_str() {
            "version" => {
                refuse(!(is_integer(x84)), at85, "not integer")?;
                refuse(below(x84, 1), at85, "below 1")?;
                refuse(above(x84, 65535), at85, "above 65535")?;
            }
            "artifact_id" => {
                check_artifact_id(x84, at85)?;
            }
            "kind" => {
                check_artifact_kind(x84, at85)?;
            }
            "tenant_id" => {
                check_tenant_id(x84, at85)?;
            }
            "parent" => {
                refuse(
                    !(x84.is_string() || x84.is_null()),
                    at85,
                    "not string or null",
                )?;
                refuse(!fits(&RE_1, x84), at85, "does not match ^[0-9a-f]{64}$")?;
            }
            "blobs" => {
                refuse(!(x84.is_array()), at85, "not array")?;
                refuse(items_below(x84, 1), at85, "fewer than 1 items")?;
                refuse(items_above(x84, 16384), at85, "more than 16384 items")?;
                for (i, x86) in x84.as_array().into_iter().flatten().enumerate() {
                    let at87 = &At::Index(at85, i);
                    check_artifact_blob(x86, at87)?;
                }
            }
            _ => {
                return at85.fail("unknown field");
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
    for (k88, x89) in v.as_object().into_iter().flatten() {
        let at90 = &At::Key(at, k88);
        match k88.as_str() {
            "state" => {
                check_artifact_progress_state(x89, at90)?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x89, at90).is_ok())
                    + usize::from(x89.is_null());
                refuse(
                    matched != 1,
                    at90,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready_revision" => {
                refuse(
                    !(is_integer(x89) || x89.is_null()),
                    at90,
                    "not integer or null",
                )?;
                refuse(below(x89, 1), at90, "below 1")?;
            }
            "error" => {
                refuse(
                    !(x89.is_string() || x89.is_null()),
                    at90,
                    "not string or null",
                )?;
            }
            _ => {
                return at90.fail("unknown field");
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
    for (k91, x92) in v.as_object().into_iter().flatten() {
        let at93 = &At::Key(at, k91);
        match k91.as_str() {
            "node_instance_key" => {
                refuse(!(x92.is_string()), at93, "not string")?;
                refuse(chars_below(x92, 1), at93, "shorter than 1 characters")?;
                refuse(chars_above(x92, 256), at93, "longer than 256 characters")?;
            }
            "endpoint_id" => {
                refuse(!(x92.is_string()), at93, "not string")?;
                refuse(chars_below(x92, 1), at93, "shorter than 1 characters")?;
                refuse(chars_above(x92, 256), at93, "longer than 256 characters")?;
            }
            _ => {
                return at93.fail("unknown field");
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
    for (k94, x95) in v.as_object().into_iter().flatten() {
        let at96 = &At::Key(at, k94);
        match k94.as_str() {
            "origin_id" => {
                check_origin_id(x95, at96)?;
            }
            "condemnation_id" => {
                refuse(!(is_integer(x95)), at96, "not integer")?;
                refuse(below(x95, 1), at96, "below 1")?;
            }
            "purged" => {
                refuse(!(x95.is_boolean()), at96, "not boolean")?;
            }
            _ => {
                return at96.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_query_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k97, x98) in v.as_object().into_iter().flatten() {
        let at99 = &At::Key(at, k97);
        match k97.as_str() {
            "tenant_id" => {
                check_tenant_id(x98, at99)?;
            }
            "kind" => {
                let matched = usize::from(check_artifact_kind(x98, at99).is_ok())
                    + usize::from(x98.is_null());
                refuse(
                    matched != 1,
                    at99,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at99.fail("unknown field");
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
    for (k100, x101) in v.as_object().into_iter().flatten() {
        let at102 = &At::Key(at, k100);
        match k100.as_str() {
            "operation_id" => {
                check_operation_id(x101, at102)?;
            }
            "manifest" => {
                check_artifact_manifest(x101, at102)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x101, at102)?;
            }
            "durable_locations" => {
                refuse(!(x101.is_array()), at102, "not array")?;
                refuse(items_below(x101, 1), at102, "fewer than 1 items")?;
                refuse(!unique(x101), at102, "items repeat")?;
                for (i, x103) in x101.as_array().into_iter().flatten().enumerate() {
                    let at104 = &At::Index(at102, i);
                    refuse(!(x103.is_string()), at104, "not string")?;
                }
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x101, at102).is_ok())
                    + usize::from(x101.is_null());
                refuse(
                    matched != 1,
                    at102,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x101, at102).is_ok())
                    + usize::from(x101.is_null());
                refuse(
                    matched != 1,
                    at102,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "object_digests" => {
                refuse(!(x101.is_array()), at102, "not array")?;
                refuse(!unique(x101), at102, "items repeat")?;
                for (i, x105) in x101.as_array().into_iter().flatten().enumerate() {
                    let at106 = &At::Index(at102, i);
                    check_origin_object_name(x105, at106)?;
                }
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x101) || x101.is_null()),
                    at102,
                    "not integer or null",
                )?;
                refuse(below(x101, 1), at102, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x101) || x101.is_null()),
                    at102,
                    "not integer or null",
                )?;
                refuse(below(x101, 1), at102, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x101) || x101.is_null()),
                    at102,
                    "not integer or null",
                )?;
                refuse(below(x101, 1), at102, "below 1")?;
            }
            _ => {
                return at102.fail("unknown field");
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
    for (k107, x108) in v.as_object().into_iter().flatten() {
        let at109 = &At::Key(at, k107);
        match k107.as_str() {
            "operation_id" => {
                check_operation_id(x108, at109)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x108.is_string()), at109, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x108.is_string()), at109, "not string")?;
                refuse(chars_below(x108, 1), at109, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x108, at109)?;
            }
            "agent_wire" => {
                check_agent_wire(x108, at109)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x108, at109).is_ok())
                    + usize::from(x108.is_null());
                refuse(
                    matched != 1,
                    at109,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x108, at109)?;
            }
            "origin" => {
                check_node_instance_key(x108, at109)?;
            }
            _ => {
                return at109.fail("unknown field");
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
    for (k110, x111) in v.as_object().into_iter().flatten() {
        let at112 = &At::Key(at, k110);
        match k110.as_str() {
            "artifact_id" => {
                check_artifact_id(x111, at112)?;
            }
            "tenant_id" => {
                check_tenant_id(x111, at112)?;
            }
            "created_by" => {
                refuse(!(x111.is_string()), at112, "not string")?;
            }
            "kind" => {
                check_artifact_kind(x111, at112)?;
            }
            "parent_id" => {
                let matched = usize::from(check_artifact_id(x111, at112).is_ok())
                    + usize::from(x111.is_null());
                refuse(
                    matched != 1,
                    at112,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "operation_id" => {
                check_operation_id(x111, at112)?;
            }
            "toolkit" => {
                check_toolkit_stage(x111, at112)?;
            }
            _ => {
                return at112.fail("unknown field");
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
    for (k113, x114) in v.as_object().into_iter().flatten() {
        let at115 = &At::Key(at, k113);
        match k113.as_str() {
            "kind" => {
                check_authorized_artifact_kind(x114, at115)?;
            }
            "sealed" => {
                let matched = usize::from(check_sealed_artifact_descriptor(x114, at115).is_ok())
                    + usize::from(x114.is_null());
                refuse(
                    matched != 1,
                    at115,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "committed" => {
                let matched = usize::from(check_committed_artifact_descriptor(x114, at115).is_ok())
                    + usize::from(x114.is_null());
                refuse(
                    matched != 1,
                    at115,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready" => {
                let matched = usize::from(check_ready_artifact_descriptor(x114, at115).is_ok())
                    + usize::from(x114.is_null());
                refuse(
                    matched != 1,
                    at115,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "held" => {
                check_held_artifact_descriptor(x114, at115)?;
            }
            _ => {
                return at115.fail("unknown field");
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
    for (k116, x117) in v.as_object().into_iter().flatten() {
        let at118 = &At::Key(at, k116);
        match k116.as_str() {
            "kind" => {
                refuse(!(x117.is_string()), at118, "not string")?;
                refuse(
                    !(matches!(x117.as_str(), Some("boot"))),
                    at118,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x117.is_string()), at118, "not string")?;
                refuse(chars_below(x117, 1), at118, "shorter than 1 characters")?;
                refuse(chars_above(x117, 256), at118, "longer than 256 characters")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x117)), at118, "not integer")?;
                refuse(below(x117, 1), at118, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x117)), at118, "not integer")?;
                refuse(below(x117, 1), at118, "below 1")?;
            }
            "vcpus_resize" => {
                check_vcpus_resize(x117, at118)?;
            }
            "mem_resize" => {
                check_mem_resize(x117, at118)?;
            }
            _ => {
                return at118.fail("unknown field");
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
    for (k119, x120) in v.as_object().into_iter().flatten() {
        let at121 = &At::Key(at, k119);
        match k119.as_str() {
            "artifact_id" => {
                check_artifact_id(x120, at121)?;
            }
            "kind" => {
                check_artifact_kind(x120, at121)?;
            }
            "tenant_id" => {
                check_tenant_id(x120, at121)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x120.is_string()), at121, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x120.is_string()), at121, "not string")?;
                refuse(chars_below(x120, 1), at121, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x120, at121)?;
            }
            "agent_wire" => {
                check_agent_wire(x120, at121)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x120, at121).is_ok())
                    + usize::from(x120.is_null());
                refuse(
                    matched != 1,
                    at121,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x120, at121)?;
            }
            "origin" => {
                check_node_instance_key(x120, at121)?;
            }
            _ => {
                return at121.fail("unknown field");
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
    for (k122, x123) in v.as_object().into_iter().flatten() {
        let at124 = &At::Key(at, k122);
        match k122.as_str() {
            "origin_id" => {
                check_origin_id(x123, at124)?;
            }
            "condemnation_id" => {
                refuse(!(is_integer(x123)), at124, "not integer")?;
                refuse(below(x123, 1), at124, "below 1")?;
            }
            "fence" => {
                refuse(!(is_integer(x123)), at124, "not integer")?;
                refuse(below(x123, 1), at124, "below 1")?;
            }
            "holder" => {
                refuse(!(x123.is_string()), at124, "not string")?;
            }
            "mode" => {
                check_condemnation_mode(x123, at124)?;
            }
            "state" => {
                check_condemnation_state(x123, at124)?;
            }
            "listed_at" => {
                refuse(!(is_integer(x123)), at124, "not integer")?;
            }
            "candidates" => {
                refuse(!(x123.is_array()), at124, "not array")?;
                refuse(!unique(x123), at124, "items repeat")?;
                for (i, x125) in x123.as_array().into_iter().flatten().enumerate() {
                    let at126 = &At::Index(at124, i);
                    check_origin_object_key(x125, at126)?;
                }
            }
            "doomed" => {
                refuse(!(x123.is_array()), at124, "not array")?;
                refuse(!unique(x123), at124, "items repeat")?;
                for (i, x127) in x123.as_array().into_iter().flatten().enumerate() {
                    let at128 = &At::Index(at124, i);
                    check_origin_object_key(x127, at128)?;
                }
            }
            "acknowledged" => {
                refuse(!(x123.is_array()), at124, "not array")?;
                for (i, x129) in x123.as_array().into_iter().flatten().enumerate() {
                    let at130 = &At::Index(at124, i);
                    check_node_instance_key(x129, at130)?;
                }
            }
            "artifacts" => {
                refuse(!(x123.is_array()), at124, "not array")?;
                refuse(!unique(x123), at124, "items repeat")?;
                for (i, x131) in x123.as_array().into_iter().flatten().enumerate() {
                    let at132 = &At::Index(at124, i);
                    check_artifact_id(x131, at132)?;
                }
            }
            "deleted" => {
                refuse(!(x123.is_boolean()), at124, "not boolean")?;
            }
            "created_at" => {
                refuse(!(is_integer(x123)), at124, "not integer")?;
            }
            "decided_at" => {
                refuse(
                    !(is_integer(x123) || x123.is_null()),
                    at124,
                    "not integer or null",
                )?;
            }
            "purged_at" => {
                refuse(
                    !(is_integer(x123) || x123.is_null()),
                    at124,
                    "not integer or null",
                )?;
            }
            _ => {
                return at124.fail("unknown field");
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
    for (k133, x134) in v.as_object().into_iter().flatten() {
        let at135 = &At::Key(at, k133);
        match k133.as_str() {
            "holder" => {
                refuse(!(x134.is_string()), at135, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x134)), at135, "not integer")?;
                refuse(below(x134, 1), at135, "below 1")?;
            }
            "acknowledged" => {
                refuse(!(x134.is_array()), at135, "not array")?;
                for (i, x136) in x134.as_array().into_iter().flatten().enumerate() {
                    let at137 = &At::Index(at135, i);
                    check_node_instance_key(x136, at137)?;
                }
            }
            "claimed" => {
                refuse(!(x134.is_array()), at135, "not array")?;
                refuse(!unique(x134), at135, "items repeat")?;
                for (i, x138) in x134.as_array().into_iter().flatten().enumerate() {
                    let at139 = &At::Index(at135, i);
                    check_origin_object_key(x138, at139)?;
                }
            }
            _ => {
                return at135.fail("unknown field");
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
    for (k140, x141) in v.as_object().into_iter().flatten() {
        let at142 = &At::Key(at, k140);
        match k140.as_str() {
            "condemnations" => {
                refuse(!(x141.is_array()), at142, "not array")?;
                for (i, x143) in x141.as_array().into_iter().flatten().enumerate() {
                    let at144 = &At::Index(at142, i);
                    check_condemnation(x143, at144)?;
                }
            }
            _ => {
                return at142.fail("unknown field");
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
    for (k145, x146) in v.as_object().into_iter().flatten() {
        let at147 = &At::Key(at, k145);
        match k145.as_str() {
            "holder" => {
                refuse(!(x146.is_string()), at147, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x146)), at147, "not integer")?;
                refuse(below(x146, 1), at147, "below 1")?;
            }
            "deleted" => {
                refuse(!(x146.is_boolean()), at147, "not boolean")?;
            }
            _ => {
                return at147.fail("unknown field");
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
            "mode" => {
                check_condemnation_mode(x149, at150)?;
            }
            "listed_at" => {
                refuse(!(is_integer(x149)), at150, "not integer")?;
            }
            "deleted_before" => {
                refuse(!(is_integer(x149)), at150, "not integer")?;
            }
            "candidates" => {
                refuse(!(x149.is_array()), at150, "not array")?;
                refuse(items_above(x149, 50000), at150, "more than 50000 items")?;
                refuse(!unique(x149), at150, "items repeat")?;
                for (i, x151) in x149.as_array().into_iter().flatten().enumerate() {
                    let at152 = &At::Index(at150, i);
                    check_origin_object_key(x151, at152)?;
                }
            }
            _ => {
                return at150.fail("unknown field");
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
    for (k153, x154) in v.as_object().into_iter().flatten() {
        let at155 = &At::Key(at, k153);
        match k153.as_str() {
            "command" => {
                refuse(!(x154.is_string()), at155, "not string")?;
                refuse(
                    !(matches!(x154.as_str(), Some("confirm"))),
                    at155,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x154, at155)?;
            }
            "tenancy" => {
                check_tenancy(x154, at155)?;
            }
            "operation_id" => {
                check_operation_id(x154, at155)?;
            }
            _ => {
                return at155.fail("unknown field");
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
    for (k156, x157) in v.as_object().into_iter().flatten() {
        let at158 = &At::Key(at, k156);
        match k156.as_str() {
            "source_node" => {
                let matched = usize::from(check_node_instance_key(x157, at158).is_ok())
                    + usize::from(x157.is_null());
                refuse(
                    matched != 1,
                    at158,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "target_node" => {
                let matched = usize::from(check_node_instance_key(x157, at158).is_ok())
                    + usize::from(x157.is_null());
                refuse(
                    matched != 1,
                    at158,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_request" => {
                let matched = usize::from(check_node_fork_source_request(x157, at158).is_ok())
                    + usize::from(x157.is_null());
                refuse(
                    matched != 1,
                    at158,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "accepted_at" => {
                refuse(!(is_integer(x157)), at158, "not integer")?;
                refuse(below(x157, 0), at158, "below 0")?;
            }
            "fork_network_authority" => {
                check_node_network_authority(x157, at158)?;
            }
            "template_prepare_request" => {
                check_node_template_prepare_request(x157, at158)?;
            }
            "template_publish" => {
                check_template_publish_plan(x157, at158)?;
            }
            "migration_on_timeout" => {
                check_handoff_on_timeout(x157, at158)?;
            }
            _ => {
                return at158.fail("unknown field");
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
    for (k159, x160) in v.as_object().into_iter().flatten() {
        let at161 = &At::Key(at, k159);
        match k159.as_str() {
            "mode" => {
                refuse(!(x160.is_string()), at161, "not string")?;
                refuse(
                    !(matches!(x160.as_str(), Some("redirect" | "proxy"))),
                    at161,
                    "not a value of the enumeration",
                )?;
            }
            "endpoint" => {
                refuse(!(x160.is_string()), at161, "not string")?;
            }
            "protocol" => {
                refuse(!(x160.is_string()), at161, "not string")?;
                refuse(
                    !(matches!(x160.as_str(), Some("sandbox-vsock-http-upgrade-v1"))),
                    at161,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at161.fail("unknown field");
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
    for (k162, x163) in v.as_object().into_iter().flatten() {
        let at164 = &At::Key(at, k162);
        match k162.as_str() {
            "node_tag" => {
                check_node_tag(x163, at164)?;
            }
            "data_plane_address" => {
                refuse(!(x163.is_string()), at164, "not string")?;
            }
            _ => {
                return at164.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_data_plane_node_table(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k165, x166) in v.as_object().into_iter().flatten() {
        let at167 = &At::Key(at, k165);
        match k165.as_str() {
            "nodes" => {
                refuse(!(x166.is_array()), at167, "not array")?;
                for (i, x168) in x166.as_array().into_iter().flatten().enumerate() {
                    let at169 = &At::Index(at167, i);
                    check_data_plane_node(x168, at169)?;
                }
            }
            _ => {
                return at167.fail("unknown field");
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
    for (k170, x171) in v.as_object().into_iter().flatten() {
        let at172 = &At::Key(at, k170);
        match k170.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x171, at172)?;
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

fn check_delete_anchor_command(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "command"), at, "missing field command")?;
    refuse(missing(v, "expect"), at, "missing field expect")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "restore_spec"), at, "missing field restore_spec")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    for (k173, x174) in v.as_object().into_iter().flatten() {
        let at175 = &At::Key(at, k173);
        match k173.as_str() {
            "command" => {
                refuse(!(x174.is_string()), at175, "not string")?;
                refuse(
                    !(matches!(x174.as_str(), Some("delete"))),
                    at175,
                    "not a value of the enumeration",
                )?;
            }
            "expect" => {
                check_anchor_expectation(x174, at175)?;
            }
            "reason" => {
                check_deleted_reason(x174, at175)?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x174, at175).is_ok())
                    + usize::from(x174.is_null());
                refuse(
                    matched != 1,
                    at175,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source" => {
                let matched = usize::from(check_node_instance_key(x174, at175).is_ok())
                    + usize::from(x174.is_null());
                refuse(
                    matched != 1,
                    at175,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "restore_spec" => {
                let matched = usize::from(check_sandbox_restore_spec(x174, at175).is_ok())
                    + usize::from(x174.is_null());
                refuse(
                    matched != 1,
                    at175,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "expires_at" => {
                refuse(!(is_integer(x174)), at175, "not integer")?;
            }
            "node_fence" => {
                check_node_anchor_fence(x174, at175)?;
            }
            _ => {
                return at175.fail("unknown field");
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
    for (k176, x177) in v.as_object().into_iter().flatten() {
        let at178 = &At::Key(at, k176);
        match k176.as_str() {
            "state" => {
                refuse(!(x177.is_string()), at178, "not string")?;
                refuse(
                    !(matches!(x177.as_str(), Some("deleted"))),
                    at178,
                    "not a value of the enumeration",
                )?;
            }
            "sandbox_id" => {
                check_sandbox_id(x177, at178)?;
            }
            "tenant_id" => {
                check_tenant_id(x177, at178)?;
            }
            "tenancy" => {
                check_tenancy(x177, at178)?;
            }
            "reason" => {
                check_deleted_reason(x177, at178)?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x177, at178).is_ok())
                    + usize::from(x177.is_null());
                refuse(
                    matched != 1,
                    at178,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source" => {
                let matched = usize::from(check_node_instance_key(x177, at178).is_ok())
                    + usize::from(x177.is_null());
                refuse(
                    matched != 1,
                    at178,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "restore_spec" => {
                let matched = usize::from(check_sandbox_restore_spec(x177, at178).is_ok())
                    + usize::from(x177.is_null());
                refuse(
                    matched != 1,
                    at178,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "expires_at" => {
                refuse(!(is_integer(x177)), at178, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x177)), at178, "not integer")?;
            }
            _ => {
                return at178.fail("unknown field");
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
    for (k179, x180) in v.as_object().into_iter().flatten() {
        let at181 = &At::Key(at, k179);
        match k179.as_str() {
            "epoch" => {
                refuse(!(x180.is_string()), at181, "not string")?;
                refuse(!fits(&RE_5, x180), at181, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x180)), at181, "not integer")?;
                refuse(below(x180, 0), at181, "below 0")?;
            }
            "names" => {
                refuse(!(x180.is_array()), at181, "not array")?;
                refuse(items_above(x180, 128), at181, "more than 128 items")?;
                for (i, x182) in x180.as_array().into_iter().flatten().enumerate() {
                    let at183 = &At::Index(at181, i);
                    refuse(!(x182.is_string()), at183, "not string")?;
                }
            }
            "agent_applied" => {
                refuse(!(x180.is_boolean()), at181, "not boolean")?;
            }
            "file_applied" => {
                refuse(!(x180.is_boolean()), at181, "not boolean")?;
            }
            "envd_applied" => {
                refuse(!(x180.is_boolean()), at181, "not boolean")?;
            }
            "operation_id" => {
                refuse(!(x180.is_string()), at181, "not string")?;
                refuse(!fits(&RE_5, x180), at181, "does not match ^[0-9a-f]{32}$")?;
            }
            "failure" => {
                refuse(!(x180.is_string()), at181, "not string")?;
                refuse(
                    chars_above(x180, 4096),
                    at181,
                    "longer than 4096 characters",
                )?;
            }
            "reader_gid" => {
                refuse(!(is_integer(x180)), at181, "not integer")?;
                refuse(below(x180, 0), at181, "below 0")?;
                refuse(above(x180, 4294967294), at181, "above 4294967294")?;
            }
            _ => {
                return at181.fail("unknown field");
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
    for (k184, x185) in v.as_object().into_iter().flatten() {
        let at186 = &At::Key(at, k184);
        match k184.as_str() {
            "node_id" => {
                check_node_id(x185, at186)?;
            }
            "instance_uid" => {
                check_instance_uid(x185, at186)?;
            }
            "state" => {
                check_evacuation_state(x185, at186)?;
            }
            "started_at" => {
                refuse(!(is_integer(x185)), at186, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x185)), at186, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x185)), at186, "not integer")?;
            }
            "started" => {
                refuse(!(is_integer(x185)), at186, "not integer")?;
                refuse(below(x185, 0), at186, "below 0")?;
            }
            "remaining" => {
                let matched = usize::from(check_evacuation_m1(x185, at186).is_ok())
                    + usize::from(x185.is_null());
                refuse(
                    matched != 1,
                    at186,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "observed_at" => {
                let matched = usize::from(check_evacuation_m2(x185, at186).is_ok())
                    + usize::from(x185.is_null());
                refuse(
                    matched != 1,
                    at186,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "failures" => {
                refuse(!(x185.is_array()), at186, "not array")?;
                refuse(items_above(x185, 1024), at186, "more than 1024 items")?;
                for (i, x187) in x185.as_array().into_iter().flatten().enumerate() {
                    let at188 = &At::Index(at186, i);
                    check_evacuation_failure(x187, at188)?;
                }
            }
            "failures_dropped" => {
                refuse(!(is_integer(x185)), at186, "not integer")?;
                refuse(below(x185, 0), at186, "below 0")?;
            }
            "admission_open_since" => {
                let matched = usize::from(check_evacuation_m3(x185, at186).is_ok())
                    + usize::from(x185.is_null());
                refuse(
                    matched != 1,
                    at186,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at186.fail("unknown field");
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
    for (k189, x190) in v.as_object().into_iter().flatten() {
        let at191 = &At::Key(at, k189);
        match k189.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x190, at191)?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x190, at191)?;
            }
            "reason" => {
                check_migration_reason(x190, at191)?;
            }
            "migration_id" => {
                let matched = usize::from(check_operation_id(x190, at191).is_ok())
                    + usize::from(x190.is_null());
                refuse(
                    matched != 1,
                    at191,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x190, at191).is_ok())
                    + usize::from(x190.is_null());
                refuse(
                    matched != 1,
                    at191,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "at" => {
                refuse(!(is_integer(x190)), at191, "not integer")?;
            }
            _ => {
                return at191.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "evacuations"), at, "missing field evacuations")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k192, x193) in v.as_object().into_iter().flatten() {
        let at194 = &At::Key(at, k192);
        match k192.as_str() {
            "evacuations" => {
                refuse(!(x193.is_array()), at194, "not array")?;
                for (i, x195) in x193.as_array().into_iter().flatten().enumerate() {
                    let at196 = &At::Index(at194, i);
                    check_evacuation(x195, at196)?;
                }
            }
            "next" => {
                let matched =
                    usize::from(check_node_id(x193, at194).is_ok()) + usize::from(x193.is_null());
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
    for (k197, x198) in v.as_object().into_iter().flatten() {
        let at199 = &At::Key(at, k197);
        match k197.as_str() {
            "instance_uid" => {
                check_instance_uid(x198, at199)?;
            }
            "state" => {
                check_evacuation_state(x198, at199)?;
            }
            "started" => {
                refuse(!(is_integer(x198)), at199, "not integer")?;
                refuse(below(x198, 0), at199, "below 0")?;
            }
            "remaining" => {
                let matched = usize::from(check_evacuation_progress_m1(x198, at199).is_ok())
                    + usize::from(x198.is_null());
                refuse(
                    matched != 1,
                    at199,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "observed_at" => {
                let matched = usize::from(check_evacuation_progress_m2(x198, at199).is_ok())
                    + usize::from(x198.is_null());
                refuse(
                    matched != 1,
                    at199,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "failures" => {
                refuse(!(x198.is_array()), at199, "not array")?;
                refuse(items_above(x198, 1024), at199, "more than 1024 items")?;
                for (i, x200) in x198.as_array().into_iter().flatten().enumerate() {
                    let at201 = &At::Index(at199, i);
                    check_evacuation_failure(x200, at201)?;
                }
            }
            "failures_dropped" => {
                refuse(!(is_integer(x198)), at199, "not integer")?;
                refuse(below(x198, 0), at199, "below 0")?;
            }
            "admission_open_since" => {
                let matched = usize::from(check_evacuation_progress_m3(x198, at199).is_ok())
                    + usize::from(x198.is_null());
                refuse(
                    matched != 1,
                    at199,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at199.fail("unknown field");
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
    for (k202, x203) in v.as_object().into_iter().flatten() {
        let at204 = &At::Key(at, k202);
        match k202.as_str() {
            "node_id" => {
                check_node_id(x203, at204)?;
            }
            "deadline_secs" => {
                refuse(!(is_integer(x203)), at204, "not integer")?;
                refuse(below(x203, 1), at204, "below 1")?;
                refuse(above(x203, 604800), at204, "above 604800")?;
            }
            _ => {
                return at204.fail("unknown field");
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
    for (k205, x206) in v.as_object().into_iter().flatten() {
        let at207 = &At::Key(at, k205);
        match k205.as_str() {
            "node_id" => {
                check_node_id(x206, at207)?;
            }
            "instance_uid" => {
                check_instance_uid(x206, at207)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x206)), at207, "not integer")?;
            }
            _ => {
                return at207.fail("unknown field");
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
    for (k208, x209) in v.as_object().into_iter().flatten() {
        let at210 = &At::Key(at, k208);
        match k208.as_str() {
            "kind" => {
                refuse(!(x209.is_string()), at210, "not string")?;
                refuse(
                    !(matches!(x209.as_str(), Some("exec"))),
                    at210,
                    "not a value of the enumeration",
                )?;
            }
            "argv" => {
                refuse(!(x209.is_array()), at210, "not array")?;
                refuse(items_below(x209, 1), at210, "fewer than 1 items")?;
                refuse(items_above(x209, 256), at210, "more than 256 items")?;
                for (i, x211) in x209.as_array().into_iter().flatten().enumerate() {
                    let at212 = &At::Index(at210, i);
                    refuse(!(x211.is_string()), at212, "not string")?;
                    refuse(chars_below(x211, 1), at212, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x211, 4096),
                        at212,
                        "longer than 4096 characters",
                    )?;
                }
            }
            _ => {
                return at210.fail("unknown field");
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
    for (k213, x214) in v.as_object().into_iter().flatten() {
        let at215 = &At::Key(at, k213);
        match k213.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x214)), at215, "not integer")?;
                refuse(below(x214, 0), at215, "below 0")?;
                refuse(above(x214, 1000), at215, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x214)), at215, "not integer")?;
                refuse(below(x214, 0), at215, "below 0")?;
                refuse(above(x214, 1000), at215, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x214)), at215, "not integer")?;
                refuse(below(x214, 0), at215, "below 0")?;
                refuse(above(x214, 1000), at215, "above 1000")?;
            }
            _ => {
                return at215.fail("unknown field");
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
    for (k216, x217) in v.as_object().into_iter().flatten() {
        let at218 = &At::Key(at, k216);
        match k216.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x217)), at218, "not integer")?;
                refuse(below(x217, 0), at218, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x217)), at218, "not integer")?;
                refuse(below(x217, 0), at218, "below 0")?;
            }
            "rescued" => {
                refuse(!(x217.is_boolean()), at218, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x217.is_boolean()), at218, "not boolean")?;
            }
            _ => {
                return at218.fail("unknown field");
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
    for (k219, x220) in v.as_object().into_iter().flatten() {
        let at221 = &At::Key(at, k219);
        match k219.as_str() {
            "total_bytes" => {
                refuse(!(is_integer(x220)), at221, "not integer")?;
                refuse(below(x220, 0), at221, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x220)), at221, "not integer")?;
                refuse(below(x220, 0), at221, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x220)), at221, "not integer")?;
                refuse(below(x220, 0), at221, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x220)), at221, "not integer")?;
                refuse(below(x220, 0), at221, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x220)), at221, "not integer")?;
                refuse(below(x220, 0), at221, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x220)), at221, "not integer")?;
                refuse(below(x220, 0), at221, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x220)), at221, "not integer")?;
                refuse(below(x220, 0), at221, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x220)), at221, "not integer")?;
                refuse(below(x220, 0), at221, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x220)), at221, "not integer")?;
                refuse(below(x220, 0), at221, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x220)), at221, "not integer")?;
                refuse(below(x220, 0), at221, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x220)), at221, "not integer")?;
                refuse(below(x220, 0), at221, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x220)), at221, "not integer")?;
                refuse(below(x220, 0), at221, "below 0")?;
            }
            "page_tables_bytes" => {
                refuse(!(is_integer(x220)), at221, "not integer")?;
                refuse(below(x220, 0), at221, "below 0")?;
            }
            _ => {
                return at221.fail("unknown field");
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
    for (k222, x223) in v.as_object().into_iter().flatten() {
        let at224 = &At::Key(at, k222);
        match k222.as_str() {
            "pid" => {
                refuse(!(is_integer(x223)), at224, "not integer")?;
                refuse(below(x223, 1), at224, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x223)), at224, "not integer")?;
                refuse(below(x223, 0), at224, "below 0")?;
            }
            "state" => {
                refuse(!(x223.is_string()), at224, "not string")?;
                refuse(chars_above(x223, 1), at224, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x223.is_string()), at224, "not string")?;
                refuse(chars_above(x223, 64), at224, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x223)), at224, "not integer")?;
                refuse(below(x223, 0), at224, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x223)), at224, "not integer")?;
                refuse(below(x223, 0), at224, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x223)), at224, "not integer")?;
                refuse(below(x223, 0), at224, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x223)), at224, "not integer")?;
                refuse(below(x223, -1000), at224, "below -1000")?;
                refuse(above(x223, 1000), at224, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x223.is_string()), at224, "not string")?;
                refuse(chars_above(x223, 256), at224, "longer than 256 characters")?;
            }
            _ => {
                return at224.fail("unknown field");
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
    for (k225, x226) in v.as_object().into_iter().flatten() {
        let at227 = &At::Key(at, k225);
        match k225.as_str() {
            "seq" => {
                refuse(!(is_integer(x226)), at227, "not integer")?;
                refuse(below(x226, 0), at227, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x226)), at227, "not integer")?;
                refuse(below(x226, 0), at227, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x226)), at227, "not integer")?;
                refuse(below(x226, 0), at227, "below 0")?;
            }
            "trigger" => {
                refuse(!(x226.is_string()), at227, "not string")?;
                refuse(
                    !(matches!(x226.as_str(), Some("timer" | "event"))),
                    at227,
                    "not a value of the enumeration",
                )?;
            }
            "period_ms" => {
                refuse(!(is_integer(x226)), at227, "not integer")?;
                refuse(below(x226, 0), at227, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x226)), at227, "not integer")?;
                refuse(below(x226, 0), at227, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x226)), at227, "not integer")?;
                refuse(below(x226, 0), at227, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x226)), at227, "not integer")?;
                refuse(below(x226, 0), at227, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x226)), at227, "not integer")?;
                refuse(below(x226, 0), at227, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x226)), at227, "not integer")?;
                refuse(below(x226, 0), at227, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x226)), at227, "not integer")?;
                refuse(below(x226, 0), at227, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x226)), at227, "not integer")?;
                refuse(below(x226, 0), at227, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x226)), at227, "not integer")?;
                refuse(below(x226, 0), at227, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x226)), at227, "not integer")?;
                refuse(below(x226, 0), at227, "below 0")?;
            }
            "truncated" => {
                refuse(!(x226.is_boolean()), at227, "not boolean")?;
            }
            "cpu" => {
                check_guest_diagnostic_cpu(x226, at227)?;
            }
            "memory" => {
                check_guest_diagnostic_memory(x226, at227)?;
            }
            "workload" => {
                check_guest_diagnostic_workload(x226, at227)?;
            }
            "guard" => {
                check_guest_diagnostic_guard(x226, at227)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x226)), at227, "not integer")?;
                refuse(below(x226, 0), at227, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x226)), at227, "not integer")?;
                refuse(below(x226, 0), at227, "below 0")?;
            }
            "top" => {
                refuse(!(x226.is_array()), at227, "not array")?;
                refuse(items_above(x226, 64), at227, "more than 64 items")?;
                for (i, x228) in x226.as_array().into_iter().flatten().enumerate() {
                    let at229 = &At::Index(at227, i);
                    check_guest_diagnostic_process(x228, at229)?;
                }
            }
            "kills" => {
                refuse(!(x226.is_array()), at227, "not array")?;
                refuse(items_above(x226, 32), at227, "more than 32 items")?;
                for (i, x230) in x226.as_array().into_iter().flatten().enumerate() {
                    let at231 = &At::Index(at227, i);
                    check_guest_oom_kill(x230, at231)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x226.is_array()), at227, "not array")?;
                refuse(items_above(x226, 32), at227, "more than 32 items")?;
                for (i, x232) in x226.as_array().into_iter().flatten().enumerate() {
                    let at233 = &At::Index(at227, i);
                    refuse(!(x232.is_string()), at233, "not string")?;
                    refuse(chars_above(x232, 256), at233, "longer than 256 characters")?;
                }
            }
            _ => {
                return at227.fail("unknown field");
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
    for (k234, x235) in v.as_object().into_iter().flatten() {
        let at236 = &At::Key(at, k234);
        match k234.as_str() {
            "current_bytes" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x235)), at236, "not integer")?;
                refuse(below(x235, 0), at236, "below 0")?;
            }
            _ => {
                return at236.fail("unknown field");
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
    for (k237, x238) in v.as_object().into_iter().flatten() {
        let at239 = &At::Key(at, k237);
        match k237.as_str() {
            "point" => {
                refuse(!(x238.is_string()), at239, "not string")?;
                refuse(
                    !(matches!(x238.as_str(), Some("before_checkpoint" | "after_restore"))),
                    at239,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                refuse(!(x238.is_string()), at239, "not string")?;
                refuse(
                    !(matches!(
                        x238.as_str(),
                        Some("checkpoint" | "restored" | "source_resumed")
                    )),
                    at239,
                    "not a value of the enumeration",
                )?;
            }
            "outcome" => {
                refuse(!(x238.is_string()), at239, "not string")?;
                refuse(
                    !(matches!(
                        x238.as_str(),
                        Some("passed" | "failed" | "timed_out" | "started")
                    )),
                    at239,
                    "not a value of the enumeration",
                )?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x238)), at239, "not integer")?;
                refuse(below(x238, 0), at239, "below 0")?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x238)), at239, "not integer")?;
                refuse(below(x238, 0), at239, "below 0")?;
            }
            _ => {
                return at239.fail("unknown field");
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
    for (k240, x241) in v.as_object().into_iter().flatten() {
        let at242 = &At::Key(at, k240);
        match k240.as_str() {
            "egress_mode" => {
                check_egress_mode(x241, at242)?;
            }
            "adapter_profile_version" => {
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

fn check_guest_oom_kill(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "pid"), at, "missing field pid")?;
    refuse(missing(v, "process"), at, "missing field process")?;
    refuse(missing(v, "at_unix_ms"), at, "missing field at_unix_ms")?;
    refuse(missing(v, "scope"), at, "missing field scope")?;
    for (k243, x244) in v.as_object().into_iter().flatten() {
        let at245 = &At::Key(at, k243);
        match k243.as_str() {
            "pid" => {
                refuse(!(is_integer(x244)), at245, "not integer")?;
                refuse(below(x244, 1), at245, "below 1")?;
            }
            "process" => {
                refuse(!(x244.is_string()), at245, "not string")?;
                refuse(chars_above(x244, 64), at245, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x244)), at245, "not integer")?;
                refuse(below(x244, 0), at245, "below 0")?;
            }
            "scope" => {
                refuse(!(x244.is_string()), at245, "not string")?;
                refuse(
                    !(matches!(x244.as_str(), Some("cgroup" | "guest" | "early"))),
                    at245,
                    "not a value of the enumeration",
                )?;
            }
            "rss_bytes" => {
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
    for (k246, x247) in v.as_object().into_iter().flatten() {
        let at248 = &At::Key(at, k246);
        match k246.as_str() {
            "name" => {
                refuse(!(x247.is_string()), at248, "not string")?;
                refuse(chars_below(x247, 1), at248, "shorter than 1 characters")?;
                refuse(chars_above(x247, 128), at248, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x247.is_boolean()), at248, "not boolean")?;
            }
            "restarts" => {
                refuse(!(is_integer(x247)), at248, "not integer")?;
                refuse(below(x247, 0), at248, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x247)), at248, "not integer")?;
                refuse(below(x247, 0), at248, "below 0")?;
            }
            "last_end" => {
                check_guest_supervised_end(x247, at248)?;
            }
            _ => {
                return at248.fail("unknown field");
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
    for (k249, x250) in v.as_object().into_iter().flatten() {
        let at251 = &At::Key(at, k249);
        match k249.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x250)), at251, "not integer")?;
                refuse(below(x250, -1), at251, "below -1")?;
                refuse(above(x250, 255), at251, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x250.is_boolean()), at251, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x250.is_boolean()), at251, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x250)), at251, "not integer")?;
                refuse(below(x250, 0), at251, "below 0")?;
            }
            _ => {
                return at251.fail("unknown field");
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
    for (k252, x253) in v.as_object().into_iter().flatten() {
        let at254 = &At::Key(at, k252);
        match k252.as_str() {
            "expect_tenancy" => {
                check_tenancy(x253, at254)?;
            }
            "target" => {
                check_node_instance_key(x253, at254)?;
            }
            "operation_id" => {
                check_operation_id(x253, at254)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x253)), at254, "not integer")?;
            }
            _ => {
                return at254.fail("unknown field");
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
    for (k255, x256) in v.as_object().into_iter().flatten() {
        let at257 = &At::Key(at, k255);
        match k255.as_str() {
            "owner" => {
                check_node_instance_key(x256, at257)?;
            }
            "tenancy" => {
                check_tenancy(x256, at257)?;
            }
            "operation_id" => {
                check_operation_id(x256, at257)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x256)), at257, "not integer")?;
            }
            _ => {
                return at257.fail("unknown field");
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
    for (k258, x259) in v.as_object().into_iter().flatten() {
        let at260 = &At::Key(at, k258);
        match k258.as_str() {
            "commit" => {
                check_archive_commit_request(x259, at260)?;
            }
            "handoff" => {
                check_handoff_plan(x259, at260)?;
            }
            "peers" => {
                check_peer_held(x259, at260)?;
            }
            "source_ms" => {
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
    for (k261, x262) in v.as_object().into_iter().flatten() {
        let at263 = &At::Key(at, k261);
        match k261.as_str() {
            "owner" => {
                check_node_instance_key(x262, at263)?;
            }
            "tenancy" => {
                check_tenancy(x262, at263)?;
            }
            "operation_id" => {
                check_operation_id(x262, at263)?;
            }
            "mode" => {
                check_handoff_adopted_mode(x262, at263)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x262, at263).is_ok())
                    + usize::from(x262.is_null());
                refuse(
                    matched != 1,
                    at263,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "activated_at_ms" => {
                refuse(!(is_integer(x262)), at263, "not integer")?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_handoff_confirm_request_m1(x262, at263).is_ok())
                    + usize::from(x262.is_null());
                refuse(
                    matched != 1,
                    at263,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at263.fail("unknown field");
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
    for (k264, x265) in v.as_object().into_iter().flatten() {
        let at266 = &At::Key(at, k264);
        match k264.as_str() {
            "kind" => {
                refuse(!(x265.is_string()), at266, "not string")?;
                refuse(
                    !(matches!(x265.as_str(), Some("paused"))),
                    at266,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at266.fail("unknown field");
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
    for (k267, x268) in v.as_object().into_iter().flatten() {
        let at269 = &At::Key(at, k267);
        match k267.as_str() {
            "migration_id" => {
                check_operation_id(x268, at269)?;
            }
            "target" => {
                check_node_instance_key(x268, at269)?;
            }
            "restore_operation_id" => {
                check_operation_id(x268, at269)?;
            }
            "mode" => {
                check_handoff_mode(x268, at269)?;
            }
            "restore_lease_secs" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 60), at269, "below 60")?;
                refuse(above(x268, 3600), at269, "above 3600")?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 2), at269, "below 2")?;
                refuse(above(x268, 16), at269, "above 16")?;
            }
            "retry_window_secs" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 1), at269, "below 1")?;
                refuse(above(x268, 86400), at269, "above 86400")?;
            }
            "restore_plan" => {
                check_handoff_restore_plan(x268, at269)?;
            }
            _ => {
                return at269.fail("unknown field");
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
    for (k270, x271) in v.as_object().into_iter().flatten() {
        let at272 = &At::Key(at, k270);
        match k270.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x271, at272)?;
            }
            "migration_id" => {
                check_operation_id(x271, at272)?;
            }
            "source" => {
                check_node_instance_key(x271, at272)?;
            }
            "artifact_id" => {
                check_artifact_id(x271, at272)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x271, at272)?;
            }
            "mode" => {
                check_handoff_expiry_mode(x271, at272)?;
            }
            "expires_at_ms" => {
                refuse(
                    !(is_integer(x271) || x271.is_null()),
                    at272,
                    "not integer or null",
                )?;
            }
            "expiry_action" => {
                let matched = usize::from(check_expiry_action(x271, at272).is_ok())
                    + usize::from(x271.is_null());
                refuse(
                    matched != 1,
                    at272,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x271)), at272, "not integer")?;
            }
            "retry_until_ms" => {
                refuse(!(is_integer(x271)), at272, "not integer")?;
            }
            "attempts" => {
                refuse(!(x271.is_array()), at272, "not array")?;
                for (i, x273) in x271.as_array().into_iter().flatten().enumerate() {
                    let at274 = &At::Index(at272, i);
                    check_handoff_attempt(x273, at274)?;
                }
            }
            "restore_plan" => {
                check_handoff_restore_plan(x271, at272)?;
            }
            "anchor" => {
                check_sandbox_anchor(x271, at272)?;
            }
            "peers" => {
                check_peer_held(x271, at272)?;
            }
            _ => {
                return at272.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_recovery_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "recoveries"), at, "missing field recoveries")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k275, x276) in v.as_object().into_iter().flatten() {
        let at277 = &At::Key(at, k275);
        match k275.as_str() {
            "recoveries" => {
                refuse(!(x276.is_array()), at277, "not array")?;
                for (i, x278) in x276.as_array().into_iter().flatten().enumerate() {
                    let at279 = &At::Index(at277, i);
                    check_handoff_recovery(x278, at279)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x276, at277).is_ok())
                    + usize::from(x276.is_null());
                refuse(
                    matched != 1,
                    at277,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at277.fail("unknown field");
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
    for (k280, x281) in v.as_object().into_iter().flatten() {
        let at282 = &At::Key(at, k280);
        match k280.as_str() {
            "operation_digest" => {
                check_manifest_digest(x281, at282)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x281, at282)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x281, at282)?;
            }
            "network_authority" => {
                check_node_network_authority(x281, at282)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x281)), at282, "not integer")?;
                refuse(below(x281, 1), at282, "below 1")?;
            }
            "archive_target" => {
                check_archive_target(x281, at282)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x281, at282)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x281, at282)?;
            }
            _ => {
                return at282.fail("unknown field");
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
    for (k283, x284) in v.as_object().into_iter().flatten() {
        let at285 = &At::Key(at, k283);
        match k283.as_str() {
            "migration_id" => {
                check_operation_id(x284, at285)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x284, at285)?;
            }
            "artifact_id" => {
                check_artifact_id(x284, at285)?;
            }
            "round" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
                refuse(below(x284, 1), at285, "below 1")?;
            }
            "memory_chain" => {
                check_blob_digest(x284, at285)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
                refuse(below(x284, 0), at285, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x284, at285)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x284, at285)?;
            }
            _ => {
                return at285.fail("unknown field");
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
    for (k286, x287) in v.as_object().into_iter().flatten() {
        let at288 = &At::Key(at, k286);
        match k286.as_str() {
            "max_rounds" => {
                refuse(!(is_integer(x287)), at288, "not integer")?;
                refuse(below(x287, 1), at288, "below 1")?;
                refuse(above(x287, 32), at288, "above 32")?;
            }
            "residual_mib" => {
                refuse(!(is_integer(x287)), at288, "not integer")?;
                refuse(below(x287, 1), at288, "below 1")?;
                refuse(above(x287, 65536), at288, "above 65536")?;
            }
            "residual_ms" => {
                refuse(!(is_integer(x287)), at288, "not integer")?;
                refuse(below(x287, 1), at288, "below 1")?;
                refuse(above(x287, 60000), at288, "above 60000")?;
            }
            "budget_secs" => {
                refuse(!(is_integer(x287)), at288, "not integer")?;
                refuse(below(x287, 1), at288, "below 1")?;
                refuse(above(x287, 600), at288, "above 600")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x287, at288)?;
            }
            _ => {
                return at288.fail("unknown field");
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
    for (k289, x290) in v.as_object().into_iter().flatten() {
        let at291 = &At::Key(at, k289);
        match k289.as_str() {
            "kind" => {
                refuse(!(x290.is_string()), at291, "not string")?;
                refuse(
                    !(matches!(x290.as_str(), Some("running"))),
                    at291,
                    "not a value of the enumeration",
                )?;
            }
            "stop_timeout_secs" => {
                refuse(!(is_integer(x290)), at291, "not integer")?;
                refuse(below(x290, 1), at291, "below 1")?;
                refuse(above(x290, 3600), at291, "above 3600")?;
            }
            "rounds" => {
                check_handoff_rounds(x290, at291)?;
            }
            _ => {
                return at291.fail("unknown field");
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
    for (k292, x293) in v.as_object().into_iter().flatten() {
        let at294 = &At::Key(at, k292);
        match k292.as_str() {
            "artifact_id" => {
                check_artifact_id(x293, at294)?;
            }
            "kind" => {
                check_artifact_kind(x293, at294)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x293, at294)?;
            }
            "tenant_id" => {
                check_tenant_id(x293, at294)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x293.is_string()), at294, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x293.is_string()), at294, "not string")?;
                refuse(chars_below(x293, 1), at294, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x293, at294)?;
            }
            "agent_wire" => {
                check_agent_wire(x293, at294)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x293, at294).is_ok())
                    + usize::from(x293.is_null());
                refuse(
                    matched != 1,
                    at294,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x293, at294)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x293)), at294, "not integer")?;
                refuse(below(x293, 1), at294, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x293)), at294, "not integer")?;
                refuse(below(x293, 1), at294, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x293)), at294, "not integer")?;
                refuse(below(x293, 1), at294, "below 1")?;
            }
            "root" => {
                check_blob_digest(x293, at294)?;
            }
            "holders" => {
                refuse(!(x293.is_array()), at294, "not array")?;
                refuse(items_below(x293, 1), at294, "fewer than 1 items")?;
                refuse(items_above(x293, 16), at294, "more than 16 items")?;
                for (i, x295) in x293.as_array().into_iter().flatten().enumerate() {
                    let at296 = &At::Index(at294, i);
                    check_peer_holder(x295, at296)?;
                }
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x293, at294).is_ok())
                    + usize::from(x293.is_null());
                refuse(
                    matched != 1,
                    at294,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x293, at294).is_ok())
                    + usize::from(x293.is_null());
                refuse(
                    matched != 1,
                    at294,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at294.fail("unknown field");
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
    for (k297, x298) in v.as_object().into_iter().flatten() {
        let at299 = &At::Key(at, k297);
        match k297.as_str() {
            "kind" => {
                refuse(!(x298.is_string()), at299, "not string")?;
                refuse(
                    !(matches!(x298.as_str(), Some("http"))),
                    at299,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x298)), at299, "not integer")?;
                refuse(below(x298, 1), at299, "below 1")?;
                refuse(above(x298, 65535), at299, "above 65535")?;
            }
            "path" => {
                refuse(!(x298.is_string()), at299, "not string")?;
                refuse(
                    chars_above(x298, 2048),
                    at299,
                    "longer than 2048 characters",
                )?;
                refuse(!fits(&RE_6, x298), at299, "does not match ^/")?;
            }
            _ => {
                return at299.fail("unknown field");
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
    for (k300, x301) in v.as_object().into_iter().flatten() {
        let at302 = &At::Key(at, k300);
        match k300.as_str() {
            "artifacts" => {
                refuse(!(x301.is_array()), at302, "not array")?;
                for (i, x303) in x301.as_array().into_iter().flatten().enumerate() {
                    let at304 = &At::Index(at302, i);
                    check_internal_artifact_record(x303, at304)?;
                }
            }
            _ => {
                return at302.fail("unknown field");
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
    for (k305, x306) in v.as_object().into_iter().flatten() {
        let at307 = &At::Key(at, k305);
        match k305.as_str() {
            "artifact_id" => {
                check_artifact_id(x306, at307)?;
            }
            "tenant_id" => {
                check_tenant_id(x306, at307)?;
            }
            "created_by" => {
                refuse(!(x306.is_string()), at307, "not string")?;
            }
            "kind" => {
                check_artifact_kind(x306, at307)?;
            }
            "state" => {
                check_artifact_state(x306, at307)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x306, at307).is_ok())
                    + usize::from(x306.is_null());
                refuse(
                    matched != 1,
                    at307,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x306, at307).is_ok())
                    + usize::from(x306.is_null());
                refuse(
                    matched != 1,
                    at307,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "compatibility_fingerprint" => {
                refuse(
                    !(x306.is_string() || x306.is_null()),
                    at307,
                    "not string or null",
                )?;
            }
            "cpu_template" => {
                refuse(
                    !(x306.is_string() || x306.is_null()),
                    at307,
                    "not string or null",
                )?;
                refuse(chars_below(x306, 1), at307, "shorter than 1 characters")?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x306, at307).is_ok())
                    + usize::from(x306.is_null());
                refuse(
                    matched != 1,
                    at307,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "agent_wire" => {
                let matched = usize::from(check_agent_wire(x306, at307).is_ok())
                    + usize::from(x306.is_null());
                refuse(
                    matched != 1,
                    at307,
                    "does not match exactly one member of oneOf",
                )?;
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
                let matched = usize::from(check_boot_fingerprint(x306, at307).is_ok())
                    + usize::from(x306.is_null());
                refuse(
                    matched != 1,
                    at307,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x306) || x306.is_null()),
                    at307,
                    "not integer or null",
                )?;
                refuse(below(x306, 1), at307, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x306) || x306.is_null()),
                    at307,
                    "not integer or null",
                )?;
                refuse(below(x306, 1), at307, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x306) || x306.is_null()),
                    at307,
                    "not integer or null",
                )?;
                refuse(below(x306, 1), at307, "below 1")?;
            }
            "parent_id" => {
                let matched = usize::from(check_artifact_id(x306, at307).is_ok())
                    + usize::from(x306.is_null());
                refuse(
                    matched != 1,
                    at307,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "refcount" => {
                refuse(!(is_integer(x306)), at307, "not integer")?;
                refuse(below(x306, 0), at307, "below 0")?;
            }
            "durable_locations" => {
                refuse(!(x306.is_array()), at307, "not array")?;
                refuse(!unique(x306), at307, "items repeat")?;
                for (i, x308) in x306.as_array().into_iter().flatten().enumerate() {
                    let at309 = &At::Index(at307, i);
                    refuse(!(x308.is_string()), at309, "not string")?;
                }
            }
            "held" => {
                check_peer_held(x306, at307)?;
            }
            "toolkit" => {
                check_store_toolkit_body(x306, at307)?;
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
            "object_digests" => {
                refuse(!(x306.is_array()), at307, "not array")?;
                refuse(!unique(x306), at307, "items repeat")?;
                for (i, x310) in x306.as_array().into_iter().flatten().enumerate() {
                    let at311 = &At::Index(at307, i);
                    check_origin_object_name(x310, at311)?;
                }
            }
            "grants" => {
                refuse(!(x306.is_array()), at307, "not array")?;
                refuse(items_above(x306, 1024), at307, "more than 1024 items")?;
                refuse(!unique(x306), at307, "items repeat")?;
                for (i, x312) in x306.as_array().into_iter().flatten().enumerate() {
                    let at313 = &At::Index(at307, i);
                    check_tenant_id(x312, at313)?;
                }
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x306, at307).is_ok())
                    + usize::from(x306.is_null());
                refuse(
                    matched != 1,
                    at307,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "origin" => {
                let matched = usize::from(check_node_instance_key(x306, at307).is_ok())
                    + usize::from(x306.is_null());
                refuse(
                    matched != 1,
                    at307,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "recovery" => {
                let matched = usize::from(check_recovery_binding(x306, at307).is_ok())
                    + usize::from(x306.is_null());
                refuse(
                    matched != 1,
                    at307,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready_revision" => {
                refuse(
                    !(is_integer(x306) || x306.is_null()),
                    at307,
                    "not integer or null",
                )?;
                refuse(below(x306, 1), at307, "below 1")?;
            }
            "deleted_at" => {
                refuse(
                    !(is_integer(x306) || x306.is_null()),
                    at307,
                    "not integer or null",
                )?;
            }
            "purges" => {
                refuse(!(x306.is_array()), at307, "not array")?;
                for (i, x314) in x306.as_array().into_iter().flatten().enumerate() {
                    let at315 = &At::Index(at307, i);
                    check_artifact_purge(x314, at315)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x306)), at307, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x306)), at307, "not integer")?;
            }
            _ => {
                return at307.fail("unknown field");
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
    for (k316, x317) in v.as_object().into_iter().flatten() {
        let at318 = &At::Key(at, k316);
        match k316.as_str() {
            "code" => {
                check_internal_error_code(x317, at318)?;
            }
            "message" => {
                refuse(!(x317.is_string()), at318, "not string")?;
            }
            "retryable" => {
                refuse(!(x317.is_boolean()), at318, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x317.is_string()), at318, "not string")?;
                refuse(!fits(&RE_5, x317), at318, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at318.fail("unknown field");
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
    for (k319, x320) in v.as_object().into_iter().flatten() {
        let at321 = &At::Key(at, k319);
        match k319.as_str() {
            "slot" => {
                refuse(!(is_integer(x320)), at321, "not integer")?;
                refuse(below(x320, 0), at321, "below 0")?;
            }
            "state" => {
                check_operation_child_state(x320, at321)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x320, at321).is_ok())
                    + usize::from(x320.is_null());
                refuse(
                    matched != 1,
                    at321,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "node_operation_id" => {
                let matched = usize::from(check_operation_id(x320, at321).is_ok())
                    + usize::from(x320.is_null());
                refuse(
                    matched != 1,
                    at321,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "nodes" => {
                refuse(!(x320.is_array()), at321, "not array")?;
                refuse(items_above(x320, 8), at321, "more than 8 items")?;
                for (i, x322) in x320.as_array().into_iter().flatten().enumerate() {
                    let at323 = &At::Index(at321, i);
                    check_node_instance_key(x322, at323)?;
                }
            }
            "labels" => {
                refuse(!(x320.is_object()), at321, "not object")?;
                for (k324, x325) in x320.as_object().into_iter().flatten() {
                    let at326 = &At::Key(at321, k324);
                    refuse(!(x325.is_string()), at326, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x320, at321)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x320, at321)?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x320, at321).is_ok())
                    + usize::from(x320.is_null());
                refuse(
                    matched != 1,
                    at321,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "archive_target" => {
                check_archive_target(x320, at321)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x320, at321)?;
            }
            _ => {
                return at321.fail("unknown field");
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
    for (k327, x328) in v.as_object().into_iter().flatten() {
        let at329 = &At::Key(at, k327);
        match k327.as_str() {
            "operation_id" => {
                check_operation_id(x328, at329)?;
            }
            "tenant_id" => {
                check_tenant_id(x328, at329)?;
            }
            "idempotency_key" => {
                refuse(!(x328.is_string()), at329, "not string")?;
            }
            "request_digest" => {
                check_manifest_digest(x328, at329)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x328, at329)?;
            }
            "status" => {
                check_operation_status(x328, at329)?;
            }
            "phase" => {
                check_operation_phase(x328, at329)?;
            }
            "revision" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 1), at329, "below 1")?;
            }
            "requested_completion" => {
                check_requested_completion(x328, at329)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x328.is_array()), at329, "not array")?;
                for (i, x330) in x328.as_array().into_iter().flatten().enumerate() {
                    let at331 = &At::Index(at329, i);
                    check_internal_operation_child(x330, at331)?;
                }
            }
            "result" => {
                refuse(
                    !(x328.is_object() || x328.is_null()),
                    at329,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "deadline" => {
                refuse(
                    !(is_integer(x328) || x328.is_null()),
                    at329,
                    "not integer or null",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
            }
            _ => {
                return at329.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lifecycle_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k332, x333) in v.as_object().into_iter().flatten() {
        let at334 = &At::Key(at, k332);
        match k332.as_str() {
            "ttl_secs" => {
                refuse(
                    !(is_integer(x333) || x333.is_null()),
                    at334,
                    "not integer or null",
                )?;
                refuse(below(x333, 1), at334, "below 1")?;
                refuse(above(x333, 604800), at334, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x333, at334)?;
            }
            "auto_resume" => {
                refuse(!(x333.is_boolean()), at334, "not boolean")?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x333, at334)?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x333)), at334, "not integer")?;
                refuse(below(x333, 0), at334, "below 0")?;
                refuse(above(x333, 604800), at334, "above 604800")?;
            }
            _ => {
                return at334.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_local_only_source_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k335, x336) in v.as_object().into_iter().flatten() {
        let at337 = &At::Key(at, k335);
        match k335.as_str() {
            "kind" => {
                refuse(!(x336.is_string()), at337, "not string")?;
                refuse(
                    !(matches!(x336.as_str(), Some("local_only"))),
                    at337,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at337.fail("unknown field");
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
    for (k338, x339) in v.as_object().into_iter().flatten() {
        let at340 = &At::Key(at, k338);
        match k338.as_str() {
            "mode" => {
                check_mem_resize_mode(x339, at340)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x339)), at340, "not integer")?;
                refuse(below(x339, 1), at340, "below 1")?;
            }
            _ => {
                return at340.fail("unknown field");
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
    for (k341, x342) in v.as_object().into_iter().flatten() {
        let at343 = &At::Key(at, k341);
        match k341.as_str() {
            "document_digest" => {
                check_manifest_digest(x342, at343)?;
            }
            _ => {
                return at343.fail("unknown field");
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
    for (k344, x345) in v.as_object().into_iter().flatten() {
        let at346 = &At::Key(at, k344);
        match k344.as_str() {
            "code" => {
                refuse(!(x345.is_string()), at346, "not string")?;
                refuse(
                    !(matches!(x345.as_str(), Some("migration_failed"))),
                    at346,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                check_migration_reason(x345, at346)?;
            }
            "message" => {
                refuse(!(x345.is_string()), at346, "not string")?;
            }
            "retryable" => {
                refuse(!(x345.is_boolean()), at346, "not boolean")?;
            }
            _ => {
                return at346.fail("unknown field");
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
    for (k347, x348) in v.as_object().into_iter().flatten() {
        let at349 = &At::Key(at, k347);
        match k347.as_str() {
            "reason" => {
                check_migration_reason(x348, at349)?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x348.is_string()), at349, "not string")?;
                refuse(
                    chars_above(x348, 4096),
                    at349,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at349.fail("unknown field");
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
    for (k350, x351) in v.as_object().into_iter().flatten() {
        let at352 = &At::Key(at, k350);
        match k350.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x351, at352)?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x351, at352).is_ok()) + usize::from(x351.is_null());
                refuse(
                    matched != 1,
                    at352,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x351, at352).is_ok()) + usize::from(x351.is_null());
                refuse(
                    matched != 1,
                    at352,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x351, at352)?;
            }
            _ => {
                return at352.fail("unknown field");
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
    for (k353, x354) in v.as_object().into_iter().flatten() {
        let at355 = &At::Key(at, k353);
        match k353.as_str() {
            "source_ms" => {
                let matched = usize::from(check_migration_stop_m1(x354, at355).is_ok())
                    + usize::from(x354.is_null());
                refuse(
                    matched != 1,
                    at355,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_migration_stop_m2(x354, at355).is_ok())
                    + usize::from(x354.is_null());
                refuse(
                    matched != 1,
                    at355,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at355.fail("unknown field");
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
    for (k356, x357) in v.as_object().into_iter().flatten() {
        let at358 = &At::Key(at, k356);
        match k356.as_str() {
            "migration_id" => {
                check_operation_id(x357, at358)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x357, at358)?;
            }
            "status" => {
                check_operation_status(x357, at358)?;
            }
            "step" => {
                let matched = usize::from(check_migration_step(x357, at358).is_ok())
                    + usize::from(x357.is_null());
                refuse(
                    matched != 1,
                    at358,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x357, at358).is_ok()) + usize::from(x357.is_null());
                refuse(
                    matched != 1,
                    at358,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x357, at358).is_ok()) + usize::from(x357.is_null());
                refuse(
                    matched != 1,
                    at358,
                    "does not match exactly one member of oneOf",
                )?;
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
            "error" => {
                let matched = usize::from(check_migration_error(x357, at358).is_ok())
                    + usize::from(x357.is_null());
                refuse(
                    matched != 1,
                    at358,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stop" => {
                let matched = usize::from(check_migration_stop(x357, at358).is_ok())
                    + usize::from(x357.is_null());
                refuse(
                    matched != 1,
                    at358,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "started_at" => {
                refuse(!(is_integer(x357)), at358, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x357)), at358, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x357)), at358, "not integer")?;
            }
            _ => {
                return at358.fail("unknown field");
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
    for (k359, x360) in v.as_object().into_iter().flatten() {
        let at361 = &At::Key(at, k359);
        match k359.as_str() {
            "run_id" => {
                refuse(!(x360.is_string()), at361, "not string")?;
                refuse(!fits(&RE_5, x360), at361, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x360.is_string()), at361, "not string")?;
                refuse(!fits(&RE_5, x360), at361, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x360)), at361, "not integer")?;
                refuse(below(x360, 1), at361, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x360)), at361, "not integer")?;
                refuse(below(x360, 1), at361, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x360)), at361, "not integer")?;
                refuse(below(x360, 1), at361, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x360)), at361, "not integer")?;
                refuse(below(x360, 1), at361, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x360)), at361, "not integer")?;
                refuse(below(x360, 1), at361, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x360, at361)?;
            }
            "active_digest" => {
                check_manifest_digest(x360, at361)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x360)), at361, "not integer")?;
            }
            "failure" => {
                refuse(!(x360.is_string()), at361, "not string")?;
                refuse(
                    chars_above(x360, 4096),
                    at361,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at361.fail("unknown field");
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
    for (k362, x363) in v.as_object().into_iter().flatten() {
        let at364 = &At::Key(at, k362);
        match k362.as_str() {
            "egress_connect_v4" => {
                refuse(!(x363.is_boolean()), at364, "not boolean")?;
            }
            "egress_connect_v6" => {
                refuse(!(x363.is_boolean()), at364, "not boolean")?;
            }
            "nat64" => {
                refuse(!(x363.is_boolean()), at364, "not boolean")?;
            }
            "native_guest_families" => {
                refuse(!(x363.is_array()), at364, "not array")?;
                refuse(!unique(x363), at364, "items repeat")?;
                for (i, x365) in x363.as_array().into_iter().flatten().enumerate() {
                    let at366 = &At::Index(at364, i);
                    refuse(!(x365.is_string()), at366, "not string")?;
                    refuse(
                        !(matches!(x365.as_str(), Some("ipv4" | "ipv6"))),
                        at366,
                        "not a value of the enumeration",
                    )?;
                }
            }
            "dns" => {
                refuse(!(x363.is_boolean()), at364, "not boolean")?;
            }
            "mtu" => {
                refuse(!(is_integer(x363)), at364, "not integer")?;
                refuse(below(x363, 576), at364, "below 576")?;
                refuse(above(x363, 65535), at364, "above 65535")?;
            }
            "probe_generation" => {
                refuse(!(is_integer(x363)), at364, "not integer")?;
                refuse(below(x363, 1), at364, "below 1")?;
            }
            "observed_at" => {
                refuse(!(is_integer(x363)), at364, "not integer")?;
            }
            "valid_until" => {
                refuse(!(is_integer(x363)), at364, "not integer")?;
            }
            _ => {
                return at364.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k367, x368) in v.as_object().into_iter().flatten() {
        let at369 = &At::Key(at, k367);
        match k367.as_str() {
            "servers" => {
                refuse(!(x368.is_array()), at369, "not array")?;
                refuse(items_below(x368, 1), at369, "fewer than 1 items")?;
                refuse(items_above(x368, 3), at369, "more than 3 items")?;
                refuse(!unique(x368), at369, "items repeat")?;
                for (i, x370) in x368.as_array().into_iter().flatten().enumerate() {
                    let at371 = &At::Index(at369, i);
                    check_network_dns_server(x370, at371)?;
                }
            }
            _ => {
                return at369.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k372, x373) in v.as_object().into_iter().flatten() {
        let at374 = &At::Key(at, k372);
        match k372.as_str() {
            "address" => {
                refuse(!(x373.is_string()), at374, "not string")?;
                refuse(chars_below(x373, 2), at374, "shorter than 2 characters")?;
                refuse(chars_above(x373, 45), at374, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x373)), at374, "not integer")?;
                refuse(below(x373, 1), at374, "below 1")?;
                refuse(above(x373, 65535), at374, "above 65535")?;
            }
            _ => {
                return at374.fail("unknown field");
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
    for (k375, x376) in v.as_object().into_iter().flatten() {
        let at377 = &At::Key(at, k375);
        match k375.as_str() {
            "egress_mode" => {
                check_egress_mode(x376, at377)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x376)), at377, "not integer")?;
                refuse(below(x376, 1), at377, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x376, at377)?;
            }
            "policy" => {
                check_network_policy_selection(x376, at377)?;
            }
            "dns" => {
                check_network_dns(x376, at377)?;
            }
            _ => {
                return at377.fail("unknown field");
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
    for (k378, x379) in v.as_object().into_iter().flatten() {
        let at380 = &At::Key(at, k378);
        match k378.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x379, at380)?;
            }
            "rules" => {
                refuse(!(x379.is_array()), at380, "not array")?;
                refuse(items_below(x379, 1), at380, "fewer than 1 items")?;
                refuse(items_above(x379, 1024), at380, "more than 1024 items")?;
                for (i, x381) in x379.as_array().into_iter().flatten().enumerate() {
                    let at382 = &At::Index(at380, i);
                    check_network_policy_rule(x381, at382)?;
                }
            }
            _ => {
                return at380.fail("unknown field");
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
    for (k383, x384) in v.as_object().into_iter().flatten() {
        let at385 = &At::Key(at, k383);
        match k383.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x384)), at385, "not integer")?;
                refuse(below(x384, 0), at385, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x384, at385)?;
            }
            "restrictions" => {
                refuse(!(x384.is_array()), at385, "not array")?;
                refuse(items_above(x384, 16), at385, "more than 16 items")?;
                refuse(!unique(x384), at385, "items repeat")?;
                for (i, x386) in x384.as_array().into_iter().flatten().enumerate() {
                    let at387 = &At::Index(at385, i);
                    check_network_policy_pin(x386, at387)?;
                }
            }
            "grants" => {
                refuse(!(x384.is_array()), at385, "not array")?;
                refuse(items_above(x384, 16), at385, "more than 16 items")?;
                refuse(!unique(x384), at385, "items repeat")?;
                for (i, x388) in x384.as_array().into_iter().flatten().enumerate() {
                    let at389 = &At::Index(at385, i);
                    check_network_policy_pin(x388, at389)?;
                }
            }
            "inline_digest" => {
                refuse(!(x384.is_string()), at385, "not string")?;
                refuse(
                    !fits(&RE_3, x384),
                    at385,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at385.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_content_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    for (k390, x391) in v.as_object().into_iter().flatten() {
        let at392 = &At::Key(at, k390);
        match k390.as_str() {
            "tenant_id" => {
                check_tenant_id(x391, at392)?;
            }
            "digest" => {
                check_manifest_digest(x391, at392)?;
            }
            _ => {
                return at392.fail("unknown field");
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
    for (k393, x394) in v.as_object().into_iter().flatten() {
        let at395 = &At::Key(at, k393);
        match k393.as_str() {
            "tenant_id" => {
                check_tenant_id(x394, at395)?;
            }
            "epoch" => {
                refuse(!(x394.is_string()), at395, "not string")?;
                refuse(!fits(&RE_5, x394), at395, "does not match ^[0-9a-f]{32}$")?;
            }
            "mode" => {
                check_network_policy_sync_mode(x394, at395)?;
            }
            "after" => {
                refuse(!(is_integer(x394)), at395, "not integer")?;
                refuse(below(x394, 0), at395, "below 0")?;
            }
            "watermark" => {
                refuse(!(is_integer(x394)), at395, "not integer")?;
                refuse(below(x394, 0), at395, "below 0")?;
            }
            _ => {
                return at395.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_document(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "allow"), at, "missing field allow")?;
    refuse(missing(v, "deny"), at, "missing field deny")?;
    for (k396, x397) in v.as_object().into_iter().flatten() {
        let at398 = &At::Key(at, k396);
        match k396.as_str() {
            "allow" => {
                check_network_policy_allow(x397, at398)?;
            }
            "deny" => {
                refuse(!(x397.is_array()), at398, "not array")?;
                refuse(items_above(x397, 1024), at398, "more than 1024 items")?;
                for (i, x399) in x397.as_array().into_iter().flatten().enumerate() {
                    let at400 = &At::Index(at398, i);
                    check_network_policy_rule(x399, at400)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x397, at398)?;
            }
            _ => {
                return at398.fail("unknown field");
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
    for (k401, x402) in v.as_object().into_iter().flatten() {
        let at403 = &At::Key(at, k401);
        match k401.as_str() {
            "tenant_id" => {
                check_tenant_id(x402, at403)?;
            }
            "reference" => {
                check_network_policy_reference(x402, at403)?;
            }
            "content_digest" => {
                refuse(!(x402.is_string()), at403, "not string")?;
                refuse(
                    !fits(&RE_3, x402),
                    at403,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "state" => {
                check_network_policy_version_state(x402, at403)?;
            }
            "revision" => {
                refuse(!(is_integer(x402)), at403, "not integer")?;
                refuse(below(x402, 1), at403, "below 1")?;
            }
            "catalog_epoch" => {
                refuse(!(x402.is_string()), at403, "not string")?;
                refuse(!fits(&RE_5, x402), at403, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at403.fail("unknown field");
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
    for (k404, x405) in v.as_object().into_iter().flatten() {
        let at406 = &At::Key(at, k404);
        match k404.as_str() {
            "reference" => {
                check_network_policy_reference(x405, at406)?;
            }
            "content_digest" => {
                refuse(!(x405.is_string()), at406, "not string")?;
                refuse(
                    !fits(&RE_3, x405),
                    at406,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at406.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_port_range(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "first"), at, "missing field first")?;
    refuse(missing(v, "last"), at, "missing field last")?;
    for (k407, x408) in v.as_object().into_iter().flatten() {
        let at409 = &At::Key(at, k407);
        match k407.as_str() {
            "first" => {
                refuse(!(is_integer(x408)), at409, "not integer")?;
                refuse(below(x408, 1), at409, "below 1")?;
                refuse(above(x408, 65535), at409, "above 65535")?;
            }
            "last" => {
                refuse(!(is_integer(x408)), at409, "not integer")?;
                refuse(below(x408, 1), at409, "below 1")?;
                refuse(above(x408, 65535), at409, "above 65535")?;
            }
            _ => {
                return at409.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "metadata"), at, "missing field metadata")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    for (k410, x411) in v.as_object().into_iter().flatten() {
        let at412 = &At::Key(at, k410);
        match k410.as_str() {
            "metadata" => {
                check_network_policy_metadata(x411, at412)?;
            }
            "document" => {
                check_network_policy_document(x411, at412)?;
            }
            _ => {
                return at412.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k413, x414) in v.as_object().into_iter().flatten() {
        let at415 = &At::Key(at, k413);
        match k413.as_str() {
            "policy_id" => {
                check_network_policy_id(x414, at415)?;
            }
            "version" => {
                check_network_policy_version(x414, at415)?;
            }
            _ => {
                return at415.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k416, x417) in v.as_object().into_iter().flatten() {
        let at418 = &At::Key(at, k416);
        match k416.as_str() {
            "domains" => {
                refuse(!(x417.is_array()), at418, "not array")?;
                refuse(items_below(x417, 1), at418, "fewer than 1 items")?;
                refuse(items_above(x417, 16384), at418, "more than 16384 items")?;
                for (i, x419) in x417.as_array().into_iter().flatten().enumerate() {
                    let at420 = &At::Index(at418, i);
                    refuse(!(x419.is_string()), at420, "not string")?;
                    refuse(chars_below(x419, 1), at420, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x419, 1024),
                        at420,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x417.is_array()), at418, "not array")?;
                refuse(items_below(x417, 1), at418, "fewer than 1 items")?;
                refuse(items_above(x417, 16384), at418, "more than 16384 items")?;
                for (i, x421) in x417.as_array().into_iter().flatten().enumerate() {
                    let at422 = &At::Index(at418, i);
                    refuse(!(x421.is_string()), at422, "not string")?;
                    refuse(chars_below(x421, 1), at422, "shorter than 1 characters")?;
                    refuse(chars_above(x421, 64), at422, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x417, at418)?;
            }
            "ports" => {
                refuse(!(x417.is_array()), at418, "not array")?;
                refuse(items_below(x417, 1), at418, "fewer than 1 items")?;
                refuse(items_above(x417, 1024), at418, "more than 1024 items")?;
                for (i, x423) in x417.as_array().into_iter().flatten().enumerate() {
                    let at424 = &At::Index(at418, i);
                    check_network_policy_port_range(x423, at424)?;
                }
            }
            _ => {
                return at418.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k425, x426) in v.as_object().into_iter().flatten() {
        let at427 = &At::Key(at, k425);
        match k425.as_str() {
            "restrictions" => {
                refuse(!(x426.is_array()), at427, "not array")?;
                refuse(items_above(x426, 16), at427, "more than 16 items")?;
                refuse(!unique(x426), at427, "items repeat")?;
                for (i, x428) in x426.as_array().into_iter().flatten().enumerate() {
                    let at429 = &At::Index(at427, i);
                    check_network_policy_reference(x428, at429)?;
                }
            }
            "grants" => {
                refuse(!(x426.is_array()), at427, "not array")?;
                refuse(items_above(x426, 16), at427, "more than 16 items")?;
                refuse(!unique(x426), at427, "items repeat")?;
                for (i, x430) in x426.as_array().into_iter().flatten().enumerate() {
                    let at431 = &At::Index(at427, i);
                    check_network_policy_reference(x430, at431)?;
                }
            }
            "inline" => {
                check_network_policy_document(x426, at427)?;
            }
            _ => {
                return at427.fail("unknown field");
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
    for (k432, x433) in v.as_object().into_iter().flatten() {
        let at434 = &At::Key(at, k432);
        match k432.as_str() {
            "tenant_id" => {
                check_tenant_id(x433, at434)?;
            }
            "cursor" => {
                check_network_policy_cursor(x433, at434)?;
            }
            "limit" => {
                refuse(!(is_integer(x433)), at434, "not integer")?;
                refuse(below(x433, 1), at434, "below 1")?;
                refuse(above(x433, 128), at434, "above 128")?;
            }
            "required" => {
                refuse(!(x433.is_array()), at434, "not array")?;
                refuse(items_above(x433, 16), at434, "more than 16 items")?;
                for (i, x435) in x433.as_array().into_iter().flatten().enumerate() {
                    let at436 = &At::Index(at434, i);
                    check_network_policy_reference(x435, at436)?;
                }
            }
            _ => {
                return at434.fail("unknown field");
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
    for (k437, x438) in v.as_object().into_iter().flatten() {
        let at439 = &At::Key(at, k437);
        match k437.as_str() {
            "cursor" => {
                check_network_policy_cursor(x438, at439)?;
            }
            "has_more" => {
                refuse(!(x438.is_boolean()), at439, "not boolean")?;
            }
            "reset" => {
                refuse(!(x438.is_boolean()), at439, "not boolean")?;
            }
            "changes" => {
                refuse(!(x438.is_array()), at439, "not array")?;
                refuse(items_above(x438, 128), at439, "more than 128 items")?;
                for (i, x440) in x438.as_array().into_iter().flatten().enumerate() {
                    let at441 = &At::Index(at439, i);
                    check_network_policy_metadata(x440, at441)?;
                }
            }
            "required" => {
                refuse(!(x438.is_array()), at439, "not array")?;
                refuse(items_above(x438, 16), at439, "more than 16 items")?;
                for (i, x442) in x438.as_array().into_iter().flatten().enumerate() {
                    let at443 = &At::Index(at439, i);
                    check_network_policy_record(x442, at443)?;
                }
            }
            _ => {
                return at439.fail("unknown field");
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
    for (k444, x445) in v.as_object().into_iter().flatten() {
        let at446 = &At::Key(at, k444);
        match k444.as_str() {
            "instance" => {
                check_node_instance_key(x445, at446)?;
            }
            "probe" => {
                check_node_probe(x445, at446)?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x445)), at446, "not integer")?;
            }
            "cell_id" => {
                refuse(!(x445.is_string()), at446, "not string")?;
            }
            "reap_fence" => {
                refuse(!(is_integer(x445)), at446, "not integer")?;
                refuse(below(x445, 1), at446, "below 1")?;
            }
            _ => {
                return at446.fail("unknown field");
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
    for (k447, x448) in v.as_object().into_iter().flatten() {
        let at449 = &At::Key(at, k447);
        match k447.as_str() {
            "migration_id" => {
                check_operation_id(x448, at449)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x448, at449)?;
            }
            "tenancy" => {
                check_tenancy(x448, at449)?;
            }
            "held" => {
                check_held_artifact_descriptor(x448, at449)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x448)), at449, "not integer")?;
                refuse(below(x448, 0), at449, "below 0")?;
            }
            _ => {
                return at449.fail("unknown field");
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
    for (k450, x451) in v.as_object().into_iter().flatten() {
        let at452 = &At::Key(at, k450);
        match k450.as_str() {
            "artifact_id" => {
                check_artifact_id(x451, at452)?;
            }
            "already_held" => {
                refuse(!(x451.is_boolean()), at452, "not boolean")?;
            }
            "objects" => {
                refuse(!(is_integer(x451)), at452, "not integer")?;
                refuse(below(x451, 0), at452, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x451)), at452, "not integer")?;
                refuse(below(x451, 0), at452, "below 0")?;
            }
            _ => {
                return at452.fail("unknown field");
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
    for (k453, x454) in v.as_object().into_iter().flatten() {
        let at455 = &At::Key(at, k453);
        match k453.as_str() {
            "migration_id" => {
                check_operation_id(x454, at455)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x454, at455)?;
            }
            "memory_chain" => {
                check_blob_digest(x454, at455)?;
            }
            "holders" => {
                refuse(!(x454.is_array()), at455, "not array")?;
                refuse(items_below(x454, 1), at455, "fewer than 1 items")?;
                refuse(items_above(x454, 16), at455, "more than 16 items")?;
                for (i, x456) in x454.as_array().into_iter().flatten().enumerate() {
                    let at457 = &At::Index(at455, i);
                    check_peer_holder(x456, at457)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x454)), at455, "not integer")?;
                refuse(below(x454, 0), at455, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x454, at455)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x454, at455)?;
            }
            _ => {
                return at455.fail("unknown field");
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
    for (k458, x459) in v.as_object().into_iter().flatten() {
        let at460 = &At::Key(at, k458);
        match k458.as_str() {
            "objects" => {
                refuse(!(is_integer(x459)), at460, "not integer")?;
                refuse(below(x459, 0), at460, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x459)), at460, "not integer")?;
                refuse(below(x459, 0), at460, "below 0")?;
            }
            "fetched_bytes" => {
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

fn check_node_artifact_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    for (k461, x462) in v.as_object().into_iter().flatten() {
        let at463 = &At::Key(at, k461);
        match k461.as_str() {
            "tenant_id" => {
                check_tenant_id(x462, at463)?;
            }
            _ => {
                return at463.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "dropped"), at, "missing field dropped")?;
    for (k464, x465) in v.as_object().into_iter().flatten() {
        let at466 = &At::Key(at, k464);
        match k464.as_str() {
            "artifact_id" => {
                check_artifact_id(x465, at466)?;
            }
            "dropped" => {
                refuse(!(x465.is_boolean()), at466, "not boolean")?;
            }
            _ => {
                return at466.fail("unknown field");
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
    for (k467, x468) in v.as_object().into_iter().flatten() {
        let at469 = &At::Key(at, k467);
        match k467.as_str() {
            "kind" => {
                refuse(!(x468.is_string()), at469, "not string")?;
                refuse(
                    !(matches!(x468.as_str(), Some("boot_configured"))),
                    at469,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x468.is_string()), at469, "not string")?;
                refuse(chars_below(x468, 1), at469, "shorter than 1 characters")?;
                refuse(chars_above(x468, 256), at469, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x468, at469)?;
            }
            "mounts" => {
                refuse(!(x468.is_array()), at469, "not array")?;
                refuse(items_above(x468, 64), at469, "more than 64 items")?;
                for (i, x470) in x468.as_array().into_iter().flatten().enumerate() {
                    let at471 = &At::Index(at469, i);
                    check_node_mount_declaration(x470, at471)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x468, at469)?;
            }
            "toolkit_mounts" => {
                refuse(!(x468.is_array()), at469, "not array")?;
                refuse(items_above(x468, 8), at469, "more than 8 items")?;
                for (i, x472) in x468.as_array().into_iter().flatten().enumerate() {
                    let at473 = &At::Index(at469, i);
                    check_node_toolkit_mount(x472, at473)?;
                }
            }
            "export_path" => {
                refuse(!(x468.is_string()), at469, "not string")?;
                refuse(chars_below(x468, 2), at469, "shorter than 2 characters")?;
                refuse(
                    chars_above(x468, 4096),
                    at469,
                    "longer than 4096 characters",
                )?;
            }
            "warm" => {
                check_node_warm_spec(x468, at469)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x468)), at469, "not integer")?;
                refuse(below(x468, 1), at469, "below 1")?;
                refuse(above(x468, 32), at469, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x468, at469)?;
            }
            _ => {
                return at469.fail("unknown field");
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
    for (k474, x475) in v.as_object().into_iter().flatten() {
        let at476 = &At::Key(at, k474);
        match k474.as_str() {
            "agent_start_uptime_us" => {
                refuse(!(is_integer(x475)), at476, "not integer")?;
                refuse(below(x475, 0), at476, "below 0")?;
            }
            "ready_uptime_us" => {
                refuse(!(is_integer(x475)), at476, "not integer")?;
                refuse(below(x475, 0), at476, "below 0")?;
            }
            _ => {
                return at476.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_boot_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    for (k477, x478) in v.as_object().into_iter().flatten() {
        let at479 = &At::Key(at, k477);
        match k477.as_str() {
            "kind" => {
                refuse(!(x478.is_string()), at479, "not string")?;
                refuse(
                    !(matches!(x478.as_str(), Some("boot_registered"))),
                    at479,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x478, at479)?;
            }
            "application" => {
                check_template_start(x478, at479)?;
            }
            "mounts" => {
                refuse(!(x478.is_array()), at479, "not array")?;
                refuse(items_above(x478, 64), at479, "more than 64 items")?;
                for (i, x480) in x478.as_array().into_iter().flatten().enumerate() {
                    let at481 = &At::Index(at479, i);
                    check_node_mount_declaration(x480, at481)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x478, at479)?;
            }
            "toolkit_mounts" => {
                refuse(!(x478.is_array()), at479, "not array")?;
                refuse(items_above(x478, 8), at479, "more than 8 items")?;
                for (i, x482) in x478.as_array().into_iter().flatten().enumerate() {
                    let at483 = &At::Index(at479, i);
                    check_node_toolkit_mount(x482, at483)?;
                }
            }
            "export_path" => {
                refuse(!(x478.is_string()), at479, "not string")?;
                refuse(chars_below(x478, 2), at479, "shorter than 2 characters")?;
                refuse(
                    chars_above(x478, 4096),
                    at479,
                    "longer than 4096 characters",
                )?;
            }
            "mount_placeholders" => {
                refuse(!(x478.is_array()), at479, "not array")?;
                refuse(items_above(x478, 16), at479, "more than 16 items")?;
                for (i, x484) in x478.as_array().into_iter().flatten().enumerate() {
                    let at485 = &At::Index(at479, i);
                    refuse(!(x484.is_string()), at485, "not string")?;
                    refuse(chars_below(x484, 2), at485, "shorter than 2 characters")?;
                    refuse(
                        chars_above(x484, 4096),
                        at485,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "warm" => {
                check_node_warm_spec(x478, at479)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x478)), at479, "not integer")?;
                refuse(below(x478, 1), at479, "below 1")?;
                refuse(above(x478, 32), at479, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x478, at479)?;
            }
            _ => {
                return at479.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_cancel_create_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k486, x487) in v.as_object().into_iter().flatten() {
        let at488 = &At::Key(at, k486);
        match k486.as_str() {
            "outcome" => {
                check_node_cancel_create_outcome(x487, at488)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x487, at488).is_ok())
                    + usize::from(x487.is_null());
                refuse(
                    matched != 1,
                    at488,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at488.fail("unknown field");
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
    for (k489, x490) in v.as_object().into_iter().flatten() {
        let at491 = &At::Key(at, k489);
        match k489.as_str() {
            "instance_uid" => {
                refuse(!(x490.is_string()), at491, "not string")?;
                refuse(!fits(&RE_5, x490), at491, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at491.fail("unknown field");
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
    for (k492, x493) in v.as_object().into_iter().flatten() {
        let at494 = &At::Key(at, k492);
        match k492.as_str() {
            "snapshot" => {
                check_node_checkpoint_snapshot_state(x493, at494)?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x493, at494).is_ok())
                    + usize::from(x493.is_null());
                refuse(
                    matched != 1,
                    at494,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "parent" => {
                check_node_checkpoint_parent_state(x493, at494)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x493, at494).is_ok())
                    + usize::from(x493.is_null());
                refuse(
                    matched != 1,
                    at494,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                check_internal_error(x493, at494)?;
            }
            _ => {
                return at494.fail("unknown field");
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
    for (k495, x496) in v.as_object().into_iter().flatten() {
        let at497 = &At::Key(at, k495);
        match k495.as_str() {
            "restore_format" => {
                check_restore_format(x496, at497)?;
            }
            "cpu_template" => {
                refuse(!(x496.is_string()), at497, "not string")?;
                refuse(chars_below(x496, 1), at497, "shorter than 1 characters")?;
            }
            _ => {
                return at497.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    for (k498, x499) in v.as_object().into_iter().flatten() {
        let at500 = &At::Key(at, k498);
        match k498.as_str() {
            "mode" => {
                check_condemnation_mode(x499, at500)?;
            }
            "candidates" => {
                refuse(!(x499.is_array()), at500, "not array")?;
                refuse(items_above(x499, 50000), at500, "more than 50000 items")?;
                refuse(!unique(x499), at500, "items repeat")?;
                for (i, x501) in x499.as_array().into_iter().flatten().enumerate() {
                    let at502 = &At::Index(at500, i);
                    check_origin_object_key(x501, at502)?;
                }
            }
            _ => {
                return at500.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation_ack(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "claimed"), at, "missing field claimed")?;
    for (k503, x504) in v.as_object().into_iter().flatten() {
        let at505 = &At::Key(at, k503);
        match k503.as_str() {
            "instance" => {
                check_node_instance_key(x504, at505)?;
            }
            "claimed" => {
                refuse(!(x504.is_array()), at505, "not array")?;
                refuse(!unique(x504), at505, "items repeat")?;
                for (i, x506) in x504.as_array().into_iter().flatten().enumerate() {
                    let at507 = &At::Index(at505, i);
                    check_origin_object_key(x506, at507)?;
                }
            }
            _ => {
                return at505.fail("unknown field");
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
    for (k508, x509) in v.as_object().into_iter().flatten() {
        let at510 = &At::Key(at, k508);
        match k508.as_str() {
            "instance" => {
                check_node_instance_key(x509, at510)?;
            }
            "cell_id" => {
                refuse(!(x509.is_string()), at510, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x509)), at510, "not integer")?;
                refuse(below(x509, 1), at510, "below 1")?;
            }
            "observed_at" => {
                refuse(!(is_integer(x509)), at510, "not integer")?;
            }
            _ => {
                return at510.fail("unknown field");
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
    for (k511, x512) in v.as_object().into_iter().flatten() {
        let at513 = &At::Key(at, k511);
        match k511.as_str() {
            "vendor" => {
                refuse(!(x512.is_string()), at513, "not string")?;
            }
            "family" => {
                refuse(!(x512.is_string()), at513, "not string")?;
            }
            "model" => {
                refuse(!(x512.is_string()), at513, "not string")?;
            }
            "meltdown" => {
                refuse(!(x512.is_string()), at513, "not string")?;
                refuse(chars_below(x512, 1), at513, "shorter than 1 characters")?;
            }
            "current_template" => {
                refuse(!(x512.is_string()), at513, "not string")?;
                refuse(chars_below(x512, 1), at513, "shorter than 1 characters")?;
            }
            "qualified_templates" => {
                refuse(!(x512.is_array()), at513, "not array")?;
                refuse(items_above(x512, 32), at513, "more than 32 items")?;
                refuse(!unique(x512), at513, "items repeat")?;
                for (i, x514) in x512.as_array().into_iter().flatten().enumerate() {
                    let at515 = &At::Index(at513, i);
                    refuse(!(x514.is_string()), at515, "not string")?;
                    refuse(chars_below(x514, 1), at515, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at513.fail("unknown field");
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
    for (k516, x517) in v.as_object().into_iter().flatten() {
        let at518 = &At::Key(at, k516);
        match k516.as_str() {
            "request_id" => {
                refuse(!(x517.is_string()), at518, "not string")?;
                refuse(!fits(&RE_5, x517), at518, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x517, at518)?;
            }
            "resources" => {
                check_resource_request(x517, at518)?;
            }
            "workload" => {
                check_node_workload(x517, at518)?;
            }
            "not_after" => {
                refuse(!(is_integer(x517)), at518, "not integer")?;
                refuse(below(x517, 0), at518, "below 0")?;
            }
            _ => {
                return at518.fail("unknown field");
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
    for (k519, x520) in v.as_object().into_iter().flatten() {
        let at521 = &At::Key(at, k519);
        match k519.as_str() {
            "outcome" => {
                check_node_create_outcome(x520, at521)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x520, at521).is_ok())
                    + usize::from(x520.is_null());
                refuse(
                    matched != 1,
                    at521,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x520, at521).is_ok())
                    + usize::from(x520.is_null());
                refuse(
                    matched != 1,
                    at521,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot" => {
                let matched = usize::from(check_node_boot_marks(x520, at521).is_ok())
                    + usize::from(x520.is_null());
                refuse(
                    matched != 1,
                    at521,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "timing" => {
                let matched = usize::from(check_node_create_timing(x520, at521).is_ok())
                    + usize::from(x520.is_null());
                refuse(
                    matched != 1,
                    at521,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "served_from" => {
                let matched = usize::from(check_served_from(x520, at521).is_ok())
                    + usize::from(x520.is_null());
                refuse(
                    matched != 1,
                    at521,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at521.fail("unknown field");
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
    for (k522, x523) in v.as_object().into_iter().flatten() {
        let at524 = &At::Key(at, k522);
        match k522.as_str() {
            "preflight_us" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            "creating_commit_us" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            "validate_us" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            "vm_start_us" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            "agent_connect_us" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            "agent_handshake_us" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            "fs_device_wait_us" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            "fs_mount_probe_us" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            "agent_ready_us" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            "running_commit_us" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            "total_us" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
                refuse(below(x523, 0), at524, "below 0")?;
            }
            _ => {
                return at524.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_discard_run_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k525, x526) in v.as_object().into_iter().flatten() {
        let at527 = &At::Key(at, k525);
        match k525.as_str() {
            "outcome" => {
                check_node_discard_run_outcome(x526, at527)?;
            }
            _ => {
                return at527.fail("unknown field");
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
    for (k528, x529) in v.as_object().into_iter().flatten() {
        let at530 = &At::Key(at, k528);
        match k528.as_str() {
            "instance_uid" => {
                refuse(!(x529.is_string()), at530, "not string")?;
                refuse(!fits(&RE_5, x529), at530, "does not match ^[0-9a-f]{32}$")?;
            }
            "tenancy" => {
                check_tenancy(x529, at530)?;
            }
            "execution_id" => {
                check_execution_id(x529, at530)?;
            }
            _ => {
                return at530.fail("unknown field");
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
    for (k531, x532) in v.as_object().into_iter().flatten() {
        let at533 = &At::Key(at, k531);
        match k531.as_str() {
            "egress_mode" => {
                check_egress_mode(x532, at533)?;
            }
            "policy_digest" => {
                refuse(!(x532.is_string()), at533, "not string")?;
                refuse(
                    !fits(&RE_3, x532),
                    at533,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "required_capabilities" => {
                refuse(!(x532.is_array()), at533, "not array")?;
                refuse(!unique(x532), at533, "items repeat")?;
                for (i, x534) in x532.as_array().into_iter().flatten().enumerate() {
                    let at535 = &At::Index(at533, i);
                    check_node_network_requirement(x534, at535)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x532)), at533, "not integer")?;
                refuse(below(x532, 1), at533, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x532, at533)?;
            }
            "policy" => {
                check_network_policy_binding(x532, at533)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x532)), at533, "not integer")?;
                refuse(below(x532, 1), at533, "below 1")?;
            }
            "dns" => {
                check_network_dns(x532, at533)?;
            }
            _ => {
                return at533.fail("unknown field");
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
    for (k536, x537) in v.as_object().into_iter().flatten() {
        let at538 = &At::Key(at, k536);
        match k536.as_str() {
            "toolkit" => {
                check_artifact_id(x537, at538)?;
            }
            "name" => {
                refuse(!(x537.is_string()), at538, "not string")?;
                refuse(
                    !fits(&RE_9, x537),
                    at538,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x537, at538)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x537)), at538, "not integer")?;
                refuse(below(x537, 1), at538, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x537)), at538, "not integer")?;
                refuse(below(x537, 0), at538, "below 0")?;
                refuse(above(x537, 23), at538, "above 23")?;
            }
            _ => {
                return at538.fail("unknown field");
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
    for (k539, x540) in v.as_object().into_iter().flatten() {
        let at541 = &At::Key(at, k539);
        match k539.as_str() {
            "tenant_id" => {
                check_tenant_id(x540, at541)?;
            }
            "toolkit" => {
                check_artifact_id(x540, at541)?;
            }
            "name" => {
                refuse(!(x540.is_string()), at541, "not string")?;
                refuse(
                    !fits(&RE_9, x540),
                    at541,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x540, at541)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x540)), at541, "not integer")?;
                refuse(below(x540, 1), at541, "below 1")?;
            }
            _ => {
                return at541.fail("unknown field");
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
    for (k542, x543) in v.as_object().into_iter().flatten() {
        let at544 = &At::Key(at, k542);
        match k542.as_str() {
            "mutation" => {
                check_node_mutation_request(x543, at544)?;
            }
            "artifact_id" => {
                check_artifact_id(x543, at544)?;
            }
            "fan_out" => {
                refuse(!(is_integer(x543)), at544, "not integer")?;
                refuse(below(x543, 0), at544, "below 0")?;
                refuse(above(x543, 16), at544, "above 16")?;
            }
            "child_plan_digest" => {
                check_manifest_digest(x543, at544)?;
            }
            "memory_compression" => {
                check_memory_compression(x543, at544)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x543)), at544, "not integer")?;
                refuse(below(x543, 100), at544, "below 100")?;
                refuse(above(x543, 600000), at544, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x543.is_boolean()), at544, "not boolean")?;
            }
            _ => {
                return at544.fail("unknown field");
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
    for (k545, x546) in v.as_object().into_iter().flatten() {
        let at547 = &At::Key(at, k545);
        match k545.as_str() {
            "network_policy_content" => {
                check_network_policy_document(x546, at547)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x546, at547)?;
            }
            "execution_id" => {
                check_execution_id(x546, at547)?;
            }
            "continuation" => {
                check_parent_continuation(x546, at547)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x546, at547)?;
            }
            _ => {
                return at547.fail("unknown field");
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
    for (k548, x549) in v.as_object().into_iter().flatten() {
        let at550 = &At::Key(at, k548);
        match k548.as_str() {
            "migration_id" => {
                check_operation_id(x549, at550)?;
            }
            "template_ref" => {
                refuse(!(x549.is_string()), at550, "not string")?;
                refuse(chars_below(x549, 1), at550, "shorter than 1 characters")?;
                refuse(chars_above(x549, 256), at550, "longer than 256 characters")?;
            }
            "resources" => {
                check_resource_request(x549, at550)?;
            }
            "egress_mode" => {
                check_egress_mode(x549, at550)?;
            }
            "ceiling_secs" => {
                refuse(!(is_integer(x549)), at550, "not integer")?;
                refuse(below(x549, 1), at550, "below 1")?;
                refuse(above(x549, 86400), at550, "above 86400")?;
            }
            "mounts" => {
                refuse(!(x549.is_object()), at550, "not object")?;
                for (k551, x552) in x549.as_object().into_iter().flatten() {
                    let at553 = &At::Key(at550, k551);
                    refuse(!(is_integer(x552)), at553, "not integer")?;
                    refuse(below(x552, 1), at553, "below 1")?;
                }
            }
            "toolkit_images" => {
                refuse(!(x549.is_array()), at550, "not array")?;
                refuse(items_above(x549, 24), at550, "more than 24 items")?;
                for (i, x554) in x549.as_array().into_iter().flatten().enumerate() {
                    let at555 = &At::Index(at550, i);
                    check_pushed_toolkit(x554, at555)?;
                }
            }
            _ => {
                return at550.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_hold_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "held_before"), at, "missing field held_before")?;
    for (k556, x557) in v.as_object().into_iter().flatten() {
        let at558 = &At::Key(at, k556);
        match k556.as_str() {
            "migration_id" => {
                check_operation_id(x557, at558)?;
            }
            "held_before" => {
                refuse(!(x557.is_boolean()), at558, "not boolean")?;
            }
            _ => {
                return at558.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    for (k559, x560) in v.as_object().into_iter().flatten() {
        let at561 = &At::Key(at, k559);
        match k559.as_str() {
            "migration_id" => {
                check_operation_id(x560, at561)?;
            }
            _ => {
                return at561.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k562, x563) in v.as_object().into_iter().flatten() {
        let at564 = &At::Key(at, k562);
        match k562.as_str() {
            "released" => {
                refuse(!(x563.is_boolean()), at564, "not boolean")?;
            }
            _ => {
                return at564.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_instance_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    for (k565, x566) in v.as_object().into_iter().flatten() {
        let at567 = &At::Key(at, k565);
        match k565.as_str() {
            "node_id" => {
                check_node_id(x566, at567)?;
            }
            "instance_uid" => {
                check_instance_uid(x566, at567)?;
            }
            _ => {
                return at567.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "run"), at, "missing field run")?;
    for (k568, x569) in v.as_object().into_iter().flatten() {
        let at570 = &At::Key(at, k568);
        match k568.as_str() {
            "mutation" => {
                check_node_mutation_request(x569, at570)?;
            }
            "run" => {
                let matched = usize::from(check_node_run_fence(x569, at570).is_ok())
                    + usize::from(x569.is_null());
                refuse(
                    matched != 1,
                    at570,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at570.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k571, x572) in v.as_object().into_iter().flatten() {
        let at573 = &At::Key(at, k571);
        match k571.as_str() {
            "delivery" => {
                check_node_live_fs_delivery(x572, at573)?;
            }
            "capture" => {
                check_node_live_fs_capture(x572, at573)?;
            }
            _ => {
                return at573.fail("unknown field");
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
    for (k574, x575) in v.as_object().into_iter().flatten() {
        let at576 = &At::Key(at, k574);
        match k574.as_str() {
            "request_id" => {
                refuse(!(x575.is_string()), at576, "not string")?;
                refuse(!fits(&RE_5, x575), at576, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x575, at576)?;
            }
            "operation_id" => {
                check_operation_id(x575, at576)?;
            }
            "operation_digest" => {
                check_manifest_digest(x575, at576)?;
            }
            "slot" => {
                refuse(!(is_integer(x575)), at576, "not integer")?;
                refuse(below(x575, 0), at576, "below 0")?;
            }
            "sandbox_id" => {
                check_sandbox_id(x575, at576)?;
            }
            "tenant_id" => {
                check_tenant_id(x575, at576)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x575, at576)?;
            }
            "resources" => {
                check_resource_request(x575, at576)?;
            }
            "class" => {
                check_sandbox_class(x575, at576)?;
            }
            "limits" => {
                check_sandbox_limits(x575, at576)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x575, at576)?;
            }
            "network" => {
                check_node_network_input(x575, at576)?;
            }
            "labels" => {
                refuse(!(x575.is_object()), at576, "not object")?;
                for (k577, x578) in x575.as_object().into_iter().flatten() {
                    let at579 = &At::Key(at576, k577);
                    refuse(!(x578.is_string()), at579, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x575, at576)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x575, at576)?;
            }
            "archive_target" => {
                check_archive_target(x575, at576)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x575, at576)?;
            }
            _ => {
                return at576.fail("unknown field");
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
    for (k580, x581) in v.as_object().into_iter().flatten() {
        let at582 = &At::Key(at, k580);
        match k580.as_str() {
            "outcome" => {
                check_node_materialize_outcome(x581, at582)?;
            }
            "slot" => {
                refuse(!(is_integer(x581)), at582, "not integer")?;
                refuse(below(x581, 0), at582, "below 0")?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x581, at582).is_ok())
                    + usize::from(x581.is_null());
                refuse(
                    matched != 1,
                    at582,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x581, at582).is_ok())
                    + usize::from(x581.is_null());
                refuse(
                    matched != 1,
                    at582,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at582.fail("unknown field");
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
    for (k583, x584) in v.as_object().into_iter().flatten() {
        let at585 = &At::Key(at, k583);
        match k583.as_str() {
            "mode" => {
                check_node_mount_dax_mode(x584, at585)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x584)), at585, "not integer")?;
                refuse(below(x584, 2), at585, "below 2")?;
                refuse(above(x584, 1048576), at585, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x584.is_boolean()), at585, "not boolean")?;
            }
            _ => {
                return at585.fail("unknown field");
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
    for (k586, x587) in v.as_object().into_iter().flatten() {
        let at588 = &At::Key(at, k586);
        match k586.as_str() {
            "name" => {
                refuse(!(x587.is_string()), at588, "not string")?;
                refuse(chars_above(x587, 32), at588, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_11, x587),
                    at588,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x587.is_string()), at588, "not string")?;
                refuse(chars_below(x587, 2), at588, "shorter than 2 characters")?;
                refuse(
                    chars_above(x587, 4096),
                    at588,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_node_mount_source(x587, at588)?;
            }
            "snapshot_policy" => {
                check_node_mount_snapshot_policy(x587, at588)?;
            }
            "device_profile" => {
                check_node_mount_device_profile(x587, at588)?;
            }
            "cache" => {
                refuse(!(x587.is_boolean()), at588, "not boolean")?;
            }
            _ => {
                return at588.fail("unknown field");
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
    for (k589, x590) in v.as_object().into_iter().flatten() {
        let at591 = &At::Key(at, k589);
        match k589.as_str() {
            "dax" => {
                check_node_mount_dax(x590, at591)?;
            }
            "cache" => {
                check_node_mount_cache_preset(x590, at591)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x590)), at591, "not integer")?;
                refuse(below(x590, 1), at591, "below 1")?;
                refuse(above(x590, 64), at591, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x590)), at591, "not integer")?;
                refuse(below(x590, 1), at591, "below 1")?;
                refuse(above(x590, 32768), at591, "above 32768")?;
            }
            _ => {
                return at591.fail("unknown field");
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
    for (k592, x593) in v.as_object().into_iter().flatten() {
        let at594 = &At::Key(at, k592);
        match k592.as_str() {
            "kind" => {
                check_node_mount_source_kind(x593, at594)?;
            }
            "path" => {
                refuse(!(x593.is_string()), at594, "not string")?;
                refuse(chars_below(x593, 1), at594, "shorter than 1 characters")?;
                refuse(
                    chars_above(x593, 4096),
                    at594,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x593.is_string()), at594, "not string")?;
                refuse(chars_below(x593, 1), at594, "shorter than 1 characters")?;
                refuse(chars_above(x593, 107), at594, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x593.is_string()), at594, "not string")?;
                refuse(chars_below(x593, 1), at594, "shorter than 1 characters")?;
                refuse(chars_above(x593, 512), at594, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x593.is_string()), at594, "not string")?;
                refuse(chars_above(x593, 64), at594, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_12, x593),
                    at594,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x593.is_string()), at594, "not string")?;
                refuse(chars_below(x593, 1), at594, "shorter than 1 characters")?;
                refuse(chars_above(x593, 256), at594, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x593.is_object()), at594, "not object")?;
                for (k595, x596) in x593.as_object().into_iter().flatten() {
                    let at597 = &At::Key(at594, k595);
                    refuse(!(x596.is_string()), at597, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x593)), at594, "not integer")?;
                refuse(below(x593, 1), at594, "below 1")?;
            }
            "fs" => {
                check_node_mount_ephemeral_fs(x593, at594)?;
            }
            "owner" => {
                refuse(!(x593.is_string()), at594, "not string")?;
                refuse(
                    !fits(&RE_13, x593),
                    at594,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x593)), at594, "not integer")?;
                refuse(below(x593, 0), at594, "below 0")?;
                refuse(above(x593, 4095), at594, "above 4095")?;
            }
            "access" => {
                check_node_mount_access(x593, at594)?;
            }
            "subpath" => {
                refuse(!(x593.is_string()), at594, "not string")?;
                refuse(chars_below(x593, 1), at594, "shorter than 1 characters")?;
                refuse(chars_above(x593, 512), at594, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x593.is_string()), at594, "not string")?;
                refuse(
                    !fits(&RE_8, x593),
                    at594,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at594.fail("unknown field");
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
    for (k598, x599) in v.as_object().into_iter().flatten() {
        let at600 = &At::Key(at, k598);
        match k598.as_str() {
            "request_id" => {
                refuse(!(x599.is_string()), at600, "not string")?;
                refuse(!fits(&RE_5, x599), at600, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x599, at600)?;
            }
            "operation_digest" => {
                check_manifest_digest(x599, at600)?;
            }
            "tenant_id" => {
                check_tenant_id(x599, at600)?;
            }
            _ => {
                return at600.fail("unknown field");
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
    for (k601, x602) in v.as_object().into_iter().flatten() {
        let at603 = &At::Key(at, k601);
        match k601.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x602)), at603, "not integer")?;
                refuse(below(x602, 0), at603, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x602, at603)?;
            }
            _ => {
                return at603.fail("unknown field");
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
    for (k604, x605) in v.as_object().into_iter().flatten() {
        let at606 = &At::Key(at, k604);
        match k604.as_str() {
            "egress_mode" => {
                check_egress_mode(x605, at606)?;
            }
            "required_capabilities" => {
                refuse(!(x605.is_array()), at606, "not array")?;
                refuse(!unique(x605), at606, "items repeat")?;
                for (i, x607) in x605.as_array().into_iter().flatten().enumerate() {
                    let at608 = &At::Index(at606, i);
                    check_node_network_requirement(x607, at608)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x605)), at606, "not integer")?;
                refuse(below(x605, 1), at606, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x605, at606)?;
            }
            "policy" => {
                check_network_policy_binding(x605, at606)?;
            }
            "inline" => {
                check_network_policy_document(x605, at606)?;
            }
            "dns" => {
                check_network_dns(x605, at606)?;
            }
            _ => {
                return at606.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_policy_prepare_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k609, x610) in v.as_object().into_iter().flatten() {
        let at611 = &At::Key(at, k609);
        match k609.as_str() {
            "tenant_id" => {
                check_tenant_id(x610, at611)?;
            }
            "required" => {
                refuse(!(x610.is_array()), at611, "not array")?;
                refuse(items_above(x610, 16), at611, "more than 16 items")?;
                refuse(!unique(x610), at611, "items repeat")?;
                for (i, x612) in x610.as_array().into_iter().flatten().enumerate() {
                    let at613 = &At::Index(at611, i);
                    check_network_policy_reference(x612, at613)?;
                }
            }
            _ => {
                return at611.fail("unknown field");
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
    for (k614, x615) in v.as_object().into_iter().flatten() {
        let at616 = &At::Key(at, k614);
        match k614.as_str() {
            "catalog" => {
                check_network_policy_sync_response(x615, at616)?;
            }
            "mandatory_epoch" => {
                refuse(!(is_integer(x615)), at616, "not integer")?;
                refuse(below(x615, 0), at616, "below 0")?;
            }
            "revoked" => {
                refuse(!(x615.is_boolean()), at616, "not boolean")?;
            }
            "ceiling" => {
                check_network_policy_pin(x615, at616)?;
            }
            _ => {
                return at616.fail("unknown field");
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
    for (k617, x618) in v.as_object().into_iter().flatten() {
        let at619 = &At::Key(at, k617);
        match k617.as_str() {
            "notice_id" => {
                refuse(!(is_integer(x618)), at619, "not integer")?;
                refuse(below(x618, 1), at619, "below 1")?;
            }
            "notice" => {
                check_node_notice_request(x618, at619)?;
            }
            "created_at" => {
                refuse(!(is_integer(x618)), at619, "not integer")?;
            }
            _ => {
                return at619.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notices"), at, "missing field notices")?;
    for (k620, x621) in v.as_object().into_iter().flatten() {
        let at622 = &At::Key(at, k620);
        match k620.as_str() {
            "notices" => {
                refuse(!(x621.is_array()), at622, "not array")?;
                refuse(items_below(x621, 1), at622, "fewer than 1 items")?;
                refuse(items_above(x621, 1024), at622, "more than 1024 items")?;
                for (i, x623) in x621.as_array().into_iter().flatten().enumerate() {
                    let at624 = &At::Index(at622, i);
                    check_node_notice_request(x623, at624)?;
                }
            }
            _ => {
                return at622.fail("unknown field");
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
    for (k625, x626) in v.as_object().into_iter().flatten() {
        let at627 = &At::Key(at, k625);
        match k625.as_str() {
            "notices" => {
                refuse(!(x626.is_array()), at627, "not array")?;
                for (i, x628) in x626.as_array().into_iter().flatten().enumerate() {
                    let at629 = &At::Index(at627, i);
                    check_node_notice(x628, at629)?;
                }
            }
            _ => {
                return at627.fail("unknown field");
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
    for (k630, x631) in v.as_object().into_iter().flatten() {
        let at632 = &At::Key(at, k630);
        match k630.as_str() {
            "kind" => {
                check_node_notice_kind(x631, at632)?;
            }
            "subject" => {
                refuse(!(x631.is_string()), at632, "not string")?;
                refuse(chars_below(x631, 1), at632, "shorter than 1 characters")?;
                refuse(chars_above(x631, 128), at632, "longer than 128 characters")?;
            }
            "node_id" => {
                check_node_id(x631, at632)?;
            }
            "instance_uid" => {
                let matched = usize::from(check_node_notice_request_m1(x631, at632).is_ok())
                    + usize::from(x631.is_null());
                refuse(
                    matched != 1,
                    at632,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x631, at632)?;
            }
            _ => {
                return at632.fail("unknown field");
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
    for (k633, x634) in v.as_object().into_iter().flatten() {
        let at635 = &At::Key(at, k633);
        match k633.as_str() {
            "operation_id" => {
                check_operation_id(x634, at635)?;
            }
            "disposition_url" => {
                refuse(!(x634.is_string()), at635, "not string")?;
            }
            "current_phase" => {
                check_node_operation_phase(x634, at635)?;
            }
            _ => {
                return at635.fail("unknown field");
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
    for (k636, x637) in v.as_object().into_iter().flatten() {
        let at638 = &At::Key(at, k636);
        match k636.as_str() {
            "operation_id" => {
                check_operation_id(x637, at638)?;
            }
            "disposition" => {
                check_disposition(x637, at638)?;
            }
            "phase" => {
                check_node_operation_phase(x637, at638)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x637, at638).is_ok())
                    + usize::from(x637.is_null());
                refuse(
                    matched != 1,
                    at638,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x637, at638).is_ok())
                    + usize::from(x637.is_null());
                refuse(
                    matched != 1,
                    at638,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "pause_sealed" => {
                let matched = usize::from(check_node_pause_sealed(x637, at638).is_ok())
                    + usize::from(x637.is_null());
                refuse(
                    matched != 1,
                    at638,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_sealed" => {
                let matched = usize::from(check_node_fork_source_sealed(x637, at638).is_ok())
                    + usize::from(x637.is_null());
                refuse(
                    matched != 1,
                    at638,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_failure" => {
                let matched = usize::from(check_node_checkpoint_failure(x637, at638).is_ok())
                    + usize::from(x637.is_null());
                refuse(
                    matched != 1,
                    at638,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x637, at638).is_ok())
                    + usize::from(x637.is_null());
                refuse(
                    matched != 1,
                    at638,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "updated_at" => {
                refuse(!(is_integer(x637)), at638, "not integer")?;
            }
            "template_published" => {
                let matched = usize::from(check_node_template_published(x637, at638).is_ok())
                    + usize::from(x637.is_null());
                refuse(
                    matched != 1,
                    at638,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at638.fail("unknown field");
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
    for (k639, x640) in v.as_object().into_iter().flatten() {
        let at641 = &At::Key(at, k639);
        match k639.as_str() {
            "mutation" => {
                check_node_mutation_request(x640, at641)?;
            }
            "kind" => {
                check_pause_kind(x640, at641)?;
            }
            "retention" => {
                check_pause_retention(x640, at641)?;
            }
            "reuse" => {
                check_snapshot_reuse(x640, at641)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x640)), at641, "not integer")?;
                refuse(below(x640, 1), at641, "below 1")?;
            }
            "archive_target" => {
                check_archive_target(x640, at641)?;
            }
            "memory_compression" => {
                check_memory_compression(x640, at641)?;
            }
            "handoff" => {
                check_handoff_plan(x640, at641)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x640)), at641, "not integer")?;
                refuse(below(x640, 100), at641, "below 100")?;
                refuse(above(x640, 600000), at641, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x640.is_boolean()), at641, "not boolean")?;
            }
            _ => {
                return at641.fail("unknown field");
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
    for (k642, x643) in v.as_object().into_iter().flatten() {
        let at644 = &At::Key(at, k642);
        match k642.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x643, at644)?;
            }
            "source_execution_id" => {
                check_execution_id(x643, at644)?;
            }
            "tenancy" => {
                check_tenancy(x643, at644)?;
            }
            "state" => {
                refuse(!(x643.is_string()), at644, "not string")?;
                refuse(
                    !(matches!(x643.as_str(), Some("paused_local_ready"))),
                    at644,
                    "not a value of the enumeration",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x643, at644)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x643, at644)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x643)), at644, "not integer")?;
            }
            _ => {
                return at644.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probed_at"), at, "missing field probed_at")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k645, x646) in v.as_object().into_iter().flatten() {
        let at647 = &At::Key(at, k645);
        match k645.as_str() {
            "probed_at" => {
                refuse(!(is_integer(x646)), at647, "not integer")?;
            }
            "outcome" => {
                refuse(!(x646.is_string()), at647, "not string")?;
                refuse(
                    !(matches!(x646.as_str(), Some("unreachable"))),
                    at647,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at647.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k648, x649) in v.as_object().into_iter().flatten() {
        let at650 = &At::Key(at, k648);
        match k648.as_str() {
            "class" => {
                check_node_publication_failure_class(x649, at650)?;
            }
            "reason" => {
                refuse(!(x649.is_string()), at650, "not string")?;
            }
            _ => {
                return at650.fail("unknown field");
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
    for (k651, x652) in v.as_object().into_iter().flatten() {
        let at653 = &At::Key(at, k651);
        match k651.as_str() {
            "operation_id" => {
                check_operation_id(x652, at653)?;
            }
            "fence" => {
                refuse(!(is_integer(x652)), at653, "not integer")?;
                refuse(below(x652, 0), at653, "below 0")?;
            }
            _ => {
                return at653.fail("unknown field");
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
    for (k654, x655) in v.as_object().into_iter().flatten() {
        let at656 = &At::Key(at, k654);
        match k654.as_str() {
            "artifact_id" => {
                check_artifact_id(x655, at656)?;
            }
            "operation_id" => {
                check_operation_id(x655, at656)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x655, at656).is_ok())
                    + usize::from(x655.is_null());
                refuse(
                    matched != 1,
                    at656,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x655, at656).is_ok())
                    + usize::from(x655.is_null());
                refuse(
                    matched != 1,
                    at656,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fence" => {
                refuse(!(is_integer(x655)), at656, "not integer")?;
                refuse(below(x655, 0), at656, "below 0")?;
            }
            "phase" => {
                check_node_publication_phase(x655, at656)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x655) || x655.is_null()),
                    at656,
                    "not integer or null",
                )?;
                refuse(below(x655, 1), at656, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x655) || x655.is_null()),
                    at656,
                    "not integer or null",
                )?;
                refuse(below(x655, 1), at656, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x655) || x655.is_null()),
                    at656,
                    "not integer or null",
                )?;
                refuse(below(x655, 1), at656, "below 1")?;
            }
            "durable_location" => {
                refuse(
                    !(x655.is_string() || x655.is_null()),
                    at656,
                    "not string or null",
                )?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x655, at656).is_ok())
                    + usize::from(x655.is_null());
                refuse(
                    matched != 1,
                    at656,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x655, at656).is_ok())
                    + usize::from(x655.is_null());
                refuse(
                    matched != 1,
                    at656,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "object_digests" => {
                refuse(!(x655.is_array()), at656, "not array")?;
                refuse(!unique(x655), at656, "items repeat")?;
                for (i, x657) in x655.as_array().into_iter().flatten().enumerate() {
                    let at658 = &At::Index(at656, i);
                    check_origin_object_name(x657, at658)?;
                }
            }
            "failure" => {
                let matched = usize::from(check_node_publication_failure(x655, at656).is_ok())
                    + usize::from(x655.is_null());
                refuse(
                    matched != 1,
                    at656,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holder" => {
                check_peer_holder(x655, at656)?;
            }
            _ => {
                return at656.fail("unknown field");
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
    for (k659, x660) in v.as_object().into_iter().flatten() {
        let at661 = &At::Key(at, k659);
        match k659.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x660, at661)?;
            }
            "version_artifact_id" => {
                check_artifact_id(x660, at661)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x660, at661)?;
            }
            "start" => {
                check_template_start(x660, at661)?;
            }
            "memory_compression" => {
                check_memory_compression(x660, at661)?;
            }
            "tools" => {
                check_template_tools(x660, at661)?;
            }
            _ => {
                return at661.fail("unknown field");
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
    for (k662, x663) in v.as_object().into_iter().flatten() {
        let at664 = &At::Key(at, k662);
        match k662.as_str() {
            "instance" => {
                check_node_instance_key(x663, at664)?;
            }
            "node_tag" => {
                check_node_tag(x663, at664)?;
            }
            "control_address" => {
                refuse(!(x663.is_string()), at664, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x663.is_string()), at664, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_record_m1(x663, at664).is_ok())
                    + usize::from(x663.is_null());
                refuse(
                    matched != 1,
                    at664,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "admitted" => {
                refuse(!(x663.is_boolean()), at664, "not boolean")?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x663)), at664, "not integer")?;
                refuse(below(x663, 1), at664, "below 1")?;
                refuse(above(x663, 300), at664, "above 300")?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x663)), at664, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x663)), at664, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x663, at664)?;
            }
            "capabilities" => {
                refuse(!(x663.is_array()), at664, "not array")?;
                refuse(!unique(x663), at664, "items repeat")?;
                for (i, x665) in x663.as_array().into_iter().flatten().enumerate() {
                    let at666 = &At::Index(at664, i);
                    refuse(!(x665.is_string()), at666, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x663, at664)?;
            }
            "network" => {
                check_network_capability(x663, at664)?;
            }
            "cpu" => {
                check_node_cpu_label(x663, at664)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x663, at664).is_ok())
                    + usize::from(x663.is_null());
                refuse(
                    matched != 1,
                    at664,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x663, at664)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x663, at664)?;
            }
            _ => {
                return at664.fail("unknown field");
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
    for (k667, x668) in v.as_object().into_iter().flatten() {
        let at669 = &At::Key(at, k667);
        match k667.as_str() {
            "view_epoch" => {
                refuse(!(is_integer(x668)), at669, "not integer")?;
                refuse(below(x668, 0), at669, "below 0")?;
            }
            "condemnations" => {
                refuse(!(x668.is_array()), at669, "not array")?;
                for (i, x670) in x668.as_array().into_iter().flatten().enumerate() {
                    let at671 = &At::Index(at669, i);
                    check_condemnation(x670, at671)?;
                }
            }
            _ => {
                return at669.fail("unknown field");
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
    for (k672, x673) in v.as_object().into_iter().flatten() {
        let at674 = &At::Key(at, k672);
        match k672.as_str() {
            "instance" => {
                check_node_instance_key(x673, at674)?;
            }
            "node_tag" => {
                check_node_tag(x673, at674)?;
            }
            "control_address" => {
                refuse(!(x673.is_string()), at674, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x673.is_string()), at674, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_registration_request_m1(x673, at674).is_ok())
                    + usize::from(x673.is_null());
                refuse(
                    matched != 1,
                    at674,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x673)), at674, "not integer")?;
                refuse(below(x673, 1), at674, "below 1")?;
                refuse(above(x673, 300), at674, "above 300")?;
            }
            "sent_at" => {
                refuse(!(is_integer(x673)), at674, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x673, at674)?;
            }
            "capabilities" => {
                refuse(!(x673.is_array()), at674, "not array")?;
                refuse(!unique(x673), at674, "items repeat")?;
                for (i, x675) in x673.as_array().into_iter().flatten().enumerate() {
                    let at676 = &At::Index(at674, i);
                    refuse(!(x675.is_string()), at676, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x673, at674)?;
            }
            "network" => {
                check_network_capability(x673, at674)?;
            }
            "cpu" => {
                check_node_cpu_label(x673, at674)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x673, at674).is_ok())
                    + usize::from(x673.is_null());
                refuse(
                    matched != 1,
                    at674,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x673, at674)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x673, at674)?;
            }
            _ => {
                return at674.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_registry_snapshot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k677, x678) in v.as_object().into_iter().flatten() {
        let at679 = &At::Key(at, k677);
        match k677.as_str() {
            "revision" => {
                refuse(!(is_integer(x678)), at679, "not integer")?;
                refuse(below(x678, 0), at679, "below 0")?;
            }
            "nodes" => {
                refuse(!(x678.is_array()), at679, "not array")?;
                for (i, x680) in x678.as_array().into_iter().flatten().enumerate() {
                    let at681 = &At::Index(at679, i);
                    check_node_record(x680, at681)?;
                }
            }
            _ => {
                return at679.fail("unknown field");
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
    for (k682, x683) in v.as_object().into_iter().flatten() {
        let at684 = &At::Key(at, k682);
        match k682.as_str() {
            "mutation" => {
                check_node_mutation_request(x683, at684)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x683)), at684, "not integer")?;
                refuse(below(x683, 1), at684, "below 1")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x683)), at684, "not integer")?;
                refuse(below(x683, 1), at684, "below 1")?;
                refuse(above(x683, 32), at684, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x683)), at684, "not integer")?;
                refuse(below(x683, 1), at684, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x683, at684)?;
            }
            _ => {
                return at684.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resource_amounts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k685, x686) in v.as_object().into_iter().flatten() {
        let at687 = &At::Key(at, k685);
        refuse(!(is_integer(x686)), at687, "not integer")?;
        refuse(below(x686, 0), at687, "below 0")?;
    }
    Ok(())
}

fn check_node_resource_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "descriptors"), at, "missing field descriptors")?;
    for (k688, x689) in v.as_object().into_iter().flatten() {
        let at690 = &At::Key(at, k688);
        match k688.as_str() {
            "revision" => {
                refuse(!(is_integer(x689)), at690, "not integer")?;
                refuse(below(x689, 1), at690, "below 1")?;
            }
            "descriptors" => {
                refuse(!(x689.is_array()), at690, "not array")?;
                for (i, x691) in x689.as_array().into_iter().flatten().enumerate() {
                    let at692 = &At::Index(at690, i);
                    refuse(!(x691.is_string()), at692, "not string")?;
                }
            }
            _ => {
                return at690.fail("unknown field");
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
    for (k693, x694) in v.as_object().into_iter().flatten() {
        let at695 = &At::Key(at, k693);
        match k693.as_str() {
            "mutation" => {
                check_node_mutation_request(x694, at695)?;
            }
            "expected_instance" => {
                check_node_instance_key(x694, at695)?;
            }
            "run" => {
                check_node_run_fence(x694, at695)?;
            }
            "restart" => {
                check_restart_application_request(x694, at695)?;
            }
            _ => {
                return at695.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_attempt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k696, x697) in v.as_object().into_iter().flatten() {
        let at698 = &At::Key(at, k696);
        match k696.as_str() {
            "tenancy" => {
                check_tenancy(x697, at698)?;
            }
            "operation_id" => {
                check_operation_id(x697, at698)?;
            }
            _ => {
                return at698.fail("unknown field");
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
    for (k699, x700) in v.as_object().into_iter().flatten() {
        let at701 = &At::Key(at, k699);
        match k699.as_str() {
            "tenancy" => {
                check_tenancy(x700, at701)?;
            }
            "operation_id" => {
                check_operation_id(x700, at701)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x700)), at701, "not integer")?;
            }
            _ => {
                return at701.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k702, x703) in v.as_object().into_iter().flatten() {
        let at704 = &At::Key(at, k702);
        match k702.as_str() {
            "outcome" => {
                check_node_restore_fence_outcome(x703, at704)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x703, at704).is_ok())
                    + usize::from(x703.is_null());
                refuse(
                    matched != 1,
                    at704,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at704.fail("unknown field");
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
    for (k705, x706) in v.as_object().into_iter().flatten() {
        let at707 = &At::Key(at, k705);
        match k705.as_str() {
            "restart_application" => {
                refuse(!(x706.is_boolean()), at707, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x706.is_string()), at707, "not string")?;
                refuse(!fits(&RE_5, x706), at707, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x706, at707)?;
            }
            "operation_digest" => {
                check_manifest_digest(x706, at707)?;
            }
            "tenant_id" => {
                check_tenant_id(x706, at707)?;
            }
            "tenancy" => {
                check_tenancy(x706, at707)?;
            }
            "instance_uid" => {
                refuse(!(x706.is_string()), at707, "not string")?;
                refuse(!fits(&RE_5, x706), at707, "does not match ^[0-9a-f]{32}$")?;
            }
            "execution_id" => {
                check_execution_id(x706, at707)?;
            }
            "resume_mode" => {
                check_resume_mode(x706, at707)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x706, at707)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x706, at707)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x706, at707)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x706, at707)?;
            }
            "lease_expires_at" => {
                refuse(!(is_integer(x706)), at707, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x706)), at707, "not integer")?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x706)), at707, "not integer")?;
                refuse(below(x706, 1), at707, "below 1")?;
            }
            "network_authority" => {
                check_node_network_authority(x706, at707)?;
            }
            "archive_target" => {
                check_archive_target(x706, at707)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x706, at707)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x706, at707)?;
            }
            "expiry" => {
                check_restore_expiry(x706, at707)?;
            }
            "activation" => {
                check_restore_activation(x706, at707)?;
            }
            _ => {
                return at707.fail("unknown field");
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
    for (k708, x709) in v.as_object().into_iter().flatten() {
        let at710 = &At::Key(at, k708);
        match k708.as_str() {
            "kind" => {
                refuse(!(x709.is_string()), at710, "not string")?;
                refuse(
                    !(matches!(x709.as_str(), Some("restore_snapshot_configured"))),
                    at710,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x709.is_string()), at710, "not string")?;
                refuse(chars_below(x709, 1), at710, "shorter than 1 characters")?;
                refuse(chars_above(x709, 256), at710, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x709, at710)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x709, at710)?;
            }
            "mounts" => {
                refuse(!(x709.is_array()), at710, "not array")?;
                refuse(items_above(x709, 64), at710, "more than 64 items")?;
                for (i, x711) in x709.as_array().into_iter().flatten().enumerate() {
                    let at712 = &At::Index(at710, i);
                    check_node_mount_declaration(x711, at712)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x709, at710)?;
            }
            _ => {
                return at710.fail("unknown field");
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
    for (k713, x714) in v.as_object().into_iter().flatten() {
        let at715 = &At::Key(at, k713);
        match k713.as_str() {
            "kind" => {
                refuse(!(x714.is_string()), at715, "not string")?;
                refuse(
                    !(matches!(x714.as_str(), Some("restore_snapshot_registered"))),
                    at715,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x714, at715)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x714, at715)?;
            }
            "application" => {
                check_template_start(x714, at715)?;
            }
            "mounts" => {
                refuse(!(x714.is_array()), at715, "not array")?;
                refuse(items_above(x714, 64), at715, "more than 64 items")?;
                for (i, x716) in x714.as_array().into_iter().flatten().enumerate() {
                    let at717 = &At::Index(at715, i);
                    check_node_mount_declaration(x716, at717)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x714, at715)?;
            }
            _ => {
                return at715.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_startup_local(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k718, x719) in v.as_object().into_iter().flatten() {
        let at720 = &At::Key(at, k718);
        match k718.as_str() {
            "kind" => {
                refuse(!(x719.is_string()), at720, "not string")?;
                refuse(
                    !(matches!(x719.as_str(), Some("restore_startup_local"))),
                    at720,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x719.is_string()), at720, "not string")?;
                refuse(chars_below(x719, 1), at720, "shorter than 1 characters")?;
                refuse(chars_above(x719, 256), at720, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x719, at720)?;
            }
            "warm" => {
                check_node_warm_spec(x719, at720)?;
            }
            "mounts" => {
                refuse(!(x719.is_array()), at720, "not array")?;
                refuse(items_above(x719, 64), at720, "more than 64 items")?;
                for (i, x721) in x719.as_array().into_iter().flatten().enumerate() {
                    let at722 = &At::Index(at720, i);
                    check_node_mount_declaration(x721, at722)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x719, at720)?;
            }
            "toolkit_mounts" => {
                refuse(!(x719.is_array()), at720, "not array")?;
                refuse(items_above(x719, 8), at720, "more than 8 items")?;
                for (i, x723) in x719.as_array().into_iter().flatten().enumerate() {
                    let at724 = &At::Index(at720, i);
                    check_node_toolkit_mount(x723, at724)?;
                }
            }
            "export_path" => {
                refuse(!(x719.is_string()), at720, "not string")?;
                refuse(chars_below(x719, 2), at720, "shorter than 2 characters")?;
                refuse(
                    chars_above(x719, 4096),
                    at720,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at720.fail("unknown field");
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
    for (k725, x726) in v.as_object().into_iter().flatten() {
        let at727 = &At::Key(at, k725);
        match k725.as_str() {
            "kind" => {
                refuse(!(x726.is_string()), at727, "not string")?;
                refuse(
                    !(matches!(x726.as_str(), Some("restore_startup_registered"))),
                    at727,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x726, at727)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x726, at727)?;
            }
            "warm" => {
                check_node_warm_spec(x726, at727)?;
            }
            "application" => {
                check_template_start(x726, at727)?;
            }
            "mounts" => {
                refuse(!(x726.is_array()), at727, "not array")?;
                refuse(items_above(x726, 64), at727, "more than 64 items")?;
                for (i, x728) in x726.as_array().into_iter().flatten().enumerate() {
                    let at729 = &At::Index(at727, i);
                    check_node_mount_declaration(x728, at729)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x726, at727)?;
            }
            "toolkit_mounts" => {
                refuse(!(x726.is_array()), at727, "not array")?;
                refuse(items_above(x726, 8), at727, "more than 8 items")?;
                for (i, x730) in x726.as_array().into_iter().flatten().enumerate() {
                    let at731 = &At::Index(at727, i);
                    check_node_toolkit_mount(x730, at731)?;
                }
            }
            "export_path" => {
                refuse(!(x726.is_string()), at727, "not string")?;
                refuse(chars_below(x726, 2), at727, "shorter than 2 characters")?;
                refuse(
                    chars_above(x726, 4096),
                    at727,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at727.fail("unknown field");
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
    for (k732, x733) in v.as_object().into_iter().flatten() {
        let at734 = &At::Key(at, k732);
        match k732.as_str() {
            "state" => {
                check_node_restore_state(x733, at734)?;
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
    for (k735, x736) in v.as_object().into_iter().flatten() {
        let at737 = &At::Key(at, k735);
        match k735.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x736, at737)?;
            }
            "execution_id" => {
                check_execution_id(x736, at737)?;
            }
            "tenancy" => {
                check_tenancy(x736, at737)?;
            }
            "seq" => {
                check_node_sequence(x736, at737)?;
            }
            "resume_mode" => {
                check_resume_mode(x736, at737)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x736, at737)?;
            }
            "effective_network" => {
                check_node_effective_network(x736, at737)?;
            }
            "data_plane" => {
                check_data_plane_endpoint(x736, at737)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x736)), at737, "not integer")?;
            }
            "application_start" => {
                check_application_start(x736, at737)?;
            }
            "resources" => {
                check_resource_request(x736, at737)?;
            }
            _ => {
                return at737.fail("unknown field");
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
    for (k738, x739) in v.as_object().into_iter().flatten() {
        let at740 = &At::Key(at, k738);
        match k738.as_str() {
            "restart_application" => {
                refuse(!(x739.is_boolean()), at740, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x739.is_string()), at740, "not string")?;
                refuse(!fits(&RE_5, x739), at740, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x739, at740)?;
            }
            "operation_digest" => {
                check_manifest_digest(x739, at740)?;
            }
            "tenant_id" => {
                check_tenant_id(x739, at740)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x739, at740)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x739, at740)?;
            }
            "network_authority" => {
                check_node_network_authority(x739, at740)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x739)), at740, "not integer")?;
                refuse(below(x739, 1), at740, "below 1")?;
                refuse(above(x739, 32), at740, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x739)), at740, "not integer")?;
                refuse(below(x739, 1), at740, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x739, at740)?;
            }
            _ => {
                return at740.fail("unknown field");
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
    for (k741, x742) in v.as_object().into_iter().flatten() {
        let at743 = &At::Key(at, k741);
        match k741.as_str() {
            "mutation" => {
                check_node_mutation_request(x742, at743)?;
            }
            "execution_id" => {
                check_execution_id(x742, at743)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x742, at743)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x742, at743)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x742, at743)?;
            }
            _ => {
                return at743.fail("unknown field");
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
    for (k744, x745) in v.as_object().into_iter().flatten() {
        let at746 = &At::Key(at, k744);
        match k744.as_str() {
            "operation_id" => {
                check_operation_id(x745, at746)?;
            }
            "blocks" => {
                refuse(!(is_integer(x745)), at746, "not integer")?;
                refuse(below(x745, 0), at746, "below 0")?;
            }
            "installs_revision" => {
                refuse(!(is_integer(x745)), at746, "not integer")?;
                refuse(below(x745, 1), at746, "below 1")?;
            }
            _ => {
                return at746.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rootfs_checkpoint_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k747, x748) in v.as_object().into_iter().flatten() {
        let at749 = &At::Key(at, k747);
        match k747.as_str() {
            "mutation" => {
                check_node_mutation_request(x748, at749)?;
            }
            _ => {
                return at749.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_run_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k750, x751) in v.as_object().into_iter().flatten() {
        let at752 = &At::Key(at, k750);
        match k750.as_str() {
            "tenancy" => {
                check_tenancy(x751, at752)?;
            }
            "execution_id" => {
                check_execution_id(x751, at752)?;
            }
            _ => {
                return at752.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k753, x754) in v.as_object().into_iter().flatten() {
        let at755 = &At::Key(at, k753);
        match k753.as_str() {
            "export_path" => {
                refuse(!(x754.is_string()), at755, "not string")?;
                refuse(chars_below(x754, 2), at755, "shorter than 2 characters")?;
                refuse(
                    chars_above(x754, 4096),
                    at755,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x754.is_array()), at755, "not array")?;
                refuse(items_above(x754, 16), at755, "more than 16 items")?;
                for (i, x756) in x754.as_array().into_iter().flatten().enumerate() {
                    let at757 = &At::Index(at755, i);
                    check_node_export(x756, at757)?;
                }
            }
            _ => {
                return at755.fail("unknown field");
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
    for (k758, x759) in v.as_object().into_iter().flatten() {
        let at760 = &At::Key(at, k758);
        match k758.as_str() {
            "mutation" => {
                check_node_mutation_request(x759, at760)?;
            }
            "labels" => {
                refuse(!(x759.is_object()), at760, "not object")?;
                for (k761, x762) in x759.as_object().into_iter().flatten() {
                    let at763 = &At::Key(at760, k761);
                    refuse(!(x762.is_string()), at763, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x759, at760)?;
            }
            _ => {
                return at760.fail("unknown field");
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
    for (k764, x765) in v.as_object().into_iter().flatten() {
        let at766 = &At::Key(at, k764);
        match k764.as_str() {
            "tenant_id" => {
                check_tenant_id(x765, at766)?;
            }
            "cursor" => {
                refuse(
                    !(x765.is_string() || x765.is_null()),
                    at766,
                    "not string or null",
                )?;
            }
            "limit" => {
                refuse(!(is_integer(x765)), at766, "not integer")?;
                refuse(below(x765, 1), at766, "below 1")?;
                refuse(above(x765, 1000), at766, "above 1000")?;
            }
            "labels" => {
                refuse(!(x765.is_object()), at766, "not object")?;
                refuse(fields_above(x765, 16), at766, "more than 16 fields")?;
                for (k767, x768) in x765.as_object().into_iter().flatten() {
                    let at769 = &At::Key(at766, k767);
                    refuse(!(x768.is_string()), at769, "not string")?;
                }
            }
            "states" => {
                refuse(!(x765.is_array()), at766, "not array")?;
                refuse(items_above(x765, 32), at766, "more than 32 items")?;
                for (i, x770) in x765.as_array().into_iter().flatten().enumerate() {
                    let at771 = &At::Index(at766, i);
                    check_node_sandbox_lifecycle(x770, at771)?;
                }
            }
            _ => {
                return at766.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_query_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k772, x773) in v.as_object().into_iter().flatten() {
        let at774 = &At::Key(at, k772);
        match k772.as_str() {
            "sandboxes" => {
                refuse(!(x773.is_array()), at774, "not array")?;
                for (i, x775) in x773.as_array().into_iter().flatten().enumerate() {
                    let at776 = &At::Index(at774, i);
                    check_node_sandbox_record(x775, at776)?;
                }
            }
            "next_cursor" => {
                refuse(
                    !(x773.is_string() || x773.is_null()),
                    at774,
                    "not string or null",
                )?;
            }
            _ => {
                return at774.fail("unknown field");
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
    for (k777, x778) in v.as_object().into_iter().flatten() {
        let at779 = &At::Key(at, k777);
        match k777.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x778, at779)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x778, at779).is_ok())
                    + usize::from(x778.is_null());
                refuse(
                    matched != 1,
                    at779,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x778, at779)?;
            }
            "template_ref" => {
                refuse(!(x778.is_string()), at779, "not string")?;
            }
            "tools_image" => {
                check_node_image_digest(x778, at779)?;
            }
            "backend" => {
                check_node_backend(x778, at779)?;
            }
            "cpu_template" => {
                refuse(!(x778.is_string()), at779, "not string")?;
                refuse(chars_below(x778, 1), at779, "shorter than 1 characters")?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x778, at779)?;
            }
            "tenancy" => {
                check_tenancy(x778, at779)?;
            }
            "owner" => {
                check_node_instance_key(x778, at779)?;
            }
            "seq" => {
                check_node_sequence(x778, at779)?;
            }
            "resources" => {
                check_resource_request(x778, at779)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x778)), at779, "not integer")?;
                refuse(below(x778, 1), at779, "below 1")?;
                refuse(above(x778, 32), at779, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x778, at779)?;
            }
            "class" => {
                check_sandbox_class(x778, at779)?;
            }
            "limits" => {
                check_sandbox_limits(x778, at779)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x778, at779)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x778, at779)?;
            }
            "labels" => {
                refuse(!(x778.is_object()), at779, "not object")?;
                for (k780, x781) in x778.as_object().into_iter().flatten() {
                    let at782 = &At::Key(at779, k780);
                    refuse(!(x781.is_string()), at782, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x778, at779)?;
            }
            "effective_network" => {
                check_node_effective_network(x778, at779)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x778, at779).is_ok())
                    + usize::from(x778.is_null());
                refuse(
                    matched != 1,
                    at779,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x778, at779).is_ok())
                    + usize::from(x778.is_null());
                refuse(
                    matched != 1,
                    at779,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x778, at779).is_ok())
                    + usize::from(x778.is_null());
                refuse(
                    matched != 1,
                    at779,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                check_artifact_id(x778, at779)?;
            }
            "application_start" => {
                check_application_start(x778, at779)?;
            }
            "warm_key" => {
                check_warm_key(x778, at779)?;
            }
            "end_reason" => {
                check_sandbox_end_reason(x778, at779)?;
            }
            "ended_here" => {
                refuse(!(x778.is_boolean()), at779, "not boolean")?;
            }
            "archive_in_flight" => {
                refuse(!(x778.is_boolean()), at779, "not boolean")?;
            }
            "mounts" => {
                refuse(!(x778.is_array()), at779, "not array")?;
                refuse(items_above(x778, 64), at779, "more than 64 items")?;
                for (i, x783) in x778.as_array().into_iter().flatten().enumerate() {
                    let at784 = &At::Index(at779, i);
                    check_node_mount_declaration(x783, at784)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x778, at779)?;
            }
            "toolkit_mounts" => {
                refuse(!(x778.is_array()), at779, "not array")?;
                refuse(items_above(x778, 8), at779, "more than 8 items")?;
                for (i, x785) in x778.as_array().into_iter().flatten().enumerate() {
                    let at786 = &At::Index(at779, i);
                    check_node_toolkit_mount(x785, at786)?;
                }
            }
            "export_path" => {
                refuse(!(x778.is_string()), at779, "not string")?;
                refuse(chars_below(x778, 2), at779, "shorter than 2 characters")?;
                refuse(
                    chars_above(x778, 4096),
                    at779,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x778.is_array()), at779, "not array")?;
                refuse(items_above(x778, 16), at779, "more than 16 items")?;
                for (i, x787) in x778.as_array().into_iter().flatten().enumerate() {
                    let at788 = &At::Index(at779, i);
                    check_node_export(x787, at788)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x778)), at779, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x778)), at779, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x778)), at779, "not integer")?;
            }
            _ => {
                return at779.fail("unknown field");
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
    for (k789, x790) in v.as_object().into_iter().flatten() {
        let at791 = &At::Key(at, k789);
        match k789.as_str() {
            "restart_application" => {
                refuse(!(x790.is_boolean()), at791, "not boolean")?;
            }
            "env" => {
                refuse(!(x790.is_object()), at791, "not object")?;
                refuse(fields_above(x790, 128), at791, "more than 128 fields")?;
                for (k792, x793) in x790.as_object().into_iter().flatten() {
                    let at794 = &At::Key(at791, k792);
                    refuse(!(x793.is_string()), at794, "not string")?;
                    refuse(
                        chars_above(x793, 32768),
                        at794,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "budget_ms" => {
                refuse(!(is_integer(x790)), at791, "not integer")?;
                refuse(below(x790, 1), at791, "below 1")?;
            }
            "request_id" => {
                refuse(!(x790.is_string()), at791, "not string")?;
                refuse(!fits(&RE_5, x790), at791, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x790, at791)?;
            }
            "operation_id" => {
                check_operation_id(x790, at791)?;
            }
            "tenant_id" => {
                check_tenant_id(x790, at791)?;
            }
            "key" => {
                check_warm_key(x790, at791)?;
            }
            "resources" => {
                check_resource_request(x790, at791)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x790, at791)?;
            }
            "network" => {
                check_node_network_input(x790, at791)?;
            }
            "labels" => {
                refuse(!(x790.is_object()), at791, "not object")?;
                for (k795, x796) in x790.as_object().into_iter().flatten() {
                    let at797 = &At::Key(at791, k795);
                    refuse(!(x796.is_string()), at797, "not string")?;
                }
            }
            "source_policy" => {
                let matched = usize::from(check_source_policy(x790, at791).is_ok())
                    + usize::from(x790.is_null());
                refuse(
                    matched != 1,
                    at791,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x790, at791)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x790, at791)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x790, at791)?;
            }
            "mounts" => {
                refuse(!(x790.is_array()), at791, "not array")?;
                refuse(items_above(x790, 16), at791, "more than 16 items")?;
                for (i, x798) in x790.as_array().into_iter().flatten().enumerate() {
                    let at799 = &At::Index(at791, i);
                    check_node_mount_declaration(x798, at799)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x790, at791)?;
            }
            "toolkit_mounts" => {
                refuse(!(x790.is_array()), at791, "not array")?;
                refuse(items_above(x790, 8), at791, "more than 8 items")?;
                for (i, x800) in x790.as_array().into_iter().flatten().enumerate() {
                    let at801 = &At::Index(at791, i);
                    check_node_toolkit_mount(x800, at801)?;
                }
            }
            "export_path" => {
                refuse(!(x790.is_string()), at791, "not string")?;
                refuse(chars_below(x790, 2), at791, "shorter than 2 characters")?;
                refuse(
                    chars_above(x790, 4096),
                    at791,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at791.fail("unknown field");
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
    for (k802, x803) in v.as_object().into_iter().flatten() {
        let at804 = &At::Key(at, k802);
        match k802.as_str() {
            "outcome" => {
                check_node_take_outcome(x803, at804)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x803, at804).is_ok())
                    + usize::from(x803.is_null());
                refuse(
                    matched != 1,
                    at804,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x803, at804).is_ok())
                    + usize::from(x803.is_null());
                refuse(
                    matched != 1,
                    at804,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at804.fail("unknown field");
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
    for (k805, x806) in v.as_object().into_iter().flatten() {
        let at807 = &At::Key(at, k805);
        match k805.as_str() {
            "mutation" => {
                check_node_mutation_request(x806, at807)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x806, at807)?;
            }
            "workload" => {
                check_node_workload(x806, at807)?;
            }
            "resources" => {
                check_resource_request(x806, at807)?;
            }
            "artifact_id" => {
                check_artifact_id(x806, at807)?;
            }
            "class" => {
                let matched = usize::from(check_node_class(x806, at807).is_ok())
                    + usize::from(x806.is_null());
                refuse(
                    matched != 1,
                    at807,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x806, at807)?;
            }
            "hydrate" => {
                refuse(!(x806.is_boolean()), at807, "not boolean")?;
            }
            _ => {
                return at807.fail("unknown field");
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
    for (k808, x809) in v.as_object().into_iter().flatten() {
        let at810 = &At::Key(at, k808);
        match k808.as_str() {
            "mutation" => {
                check_node_mutation_request(x809, at810)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x809, at810)?;
            }
            "object_compression" => {
                check_object_compression(x809, at810)?;
            }
            "origin" => {
                refuse(!(x809.is_string()), at810, "not string")?;
                refuse(chars_below(x809, 1), at810, "shorter than 1 characters")?;
                refuse(chars_above(x809, 128), at810, "longer than 128 characters")?;
            }
            "startup" => {
                check_node_publish_startup(x809, at810)?;
            }
            "drop_page_cache" => {
                refuse(!(x809.is_boolean()), at810, "not boolean")?;
            }
            _ => {
                return at810.fail("unknown field");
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
    for (k811, x812) in v.as_object().into_iter().flatten() {
        let at813 = &At::Key(at, k811);
        match k811.as_str() {
            "manifest_digest" => {
                check_manifest_digest(x812, at813)?;
            }
            "manifest" => {
                refuse(!(x812.is_object()), at813, "not object")?;
            }
            "lower_manifests" => {
                refuse(!(x812.is_array()), at813, "not array")?;
                refuse(items_above(x812, 5), at813, "more than 5 items")?;
                for (i, x814) in x812.as_array().into_iter().flatten().enumerate() {
                    let at815 = &At::Index(at813, i);
                    refuse(!(x814.is_object()), at815, "not object")?;
                }
            }
            "images" => {
                refuse(!(x812.is_array()), at813, "not array")?;
                refuse(items_below(x812, 1), at813, "fewer than 1 items")?;
                refuse(items_above(x812, 6), at813, "more than 6 items")?;
                for (i, x816) in x812.as_array().into_iter().flatten().enumerate() {
                    let at817 = &At::Index(at813, i);
                    check_published_image(x816, at817)?;
                }
            }
            "tools_drive_digest" => {
                refuse(!(x812.is_string()), at813, "not string")?;
                refuse(
                    !fits(&RE_3, x812),
                    at813,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at813.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k818, x819) in v.as_object().into_iter().flatten() {
        let at820 = &At::Key(at, k818);
        match k818.as_str() {
            "operation_id" => {
                check_operation_id(x819, at820)?;
            }
            "state" => {
                check_node_toolkit_build_state(x819, at820)?;
            }
            "digest" => {
                check_node_image_digest(x819, at820)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x819)), at820, "not integer")?;
                refuse(below(x819, 1), at820, "below 1")?;
            }
            "origin" => {
                refuse(!(x819.is_string()), at820, "not string")?;
                refuse(chars_below(x819, 1), at820, "shorter than 1 characters")?;
                refuse(chars_above(x819, 256), at820, "longer than 256 characters")?;
            }
            "error" => {
                refuse(!(x819.is_string()), at820, "not string")?;
                refuse(
                    chars_above(x819, 4096),
                    at820,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at820.fail("unknown field");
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
    for (k821, x822) in v.as_object().into_iter().flatten() {
        let at823 = &At::Key(at, k821);
        match k821.as_str() {
            "operation_id" => {
                check_operation_id(x822, at823)?;
            }
            "toolkit" => {
                check_artifact_id(x822, at823)?;
            }
            "tenant_id" => {
                check_tenant_id(x822, at823)?;
            }
            "source" => {
                check_node_toolkit_source(x822, at823)?;
            }
            "format" => {
                check_node_toolkit_format(x822, at823)?;
            }
            "extract" => {
                refuse(!(x822.is_boolean()), at823, "not boolean")?;
            }
            "owner" => {
                check_node_toolkit_owner(x822, at823)?;
            }
            "max_image_bytes" => {
                refuse(!(is_integer(x822)), at823, "not integer")?;
                refuse(below(x822, 4096), at823, "below 4096")?;
            }
            "deadline_ms" => {
                refuse(!(is_integer(x822)), at823, "not integer")?;
                refuse(below(x822, 0), at823, "below 0")?;
            }
            "allowed_hosts" => {
                refuse(!(x822.is_array()), at823, "not array")?;
                refuse(items_above(x822, 256), at823, "more than 256 items")?;
                for (i, x824) in x822.as_array().into_iter().flatten().enumerate() {
                    let at825 = &At::Index(at823, i);
                    refuse(!(x824.is_string()), at825, "not string")?;
                    refuse(chars_below(x824, 1), at825, "shorter than 1 characters")?;
                    refuse(chars_above(x824, 253), at825, "longer than 253 characters")?;
                }
            }
            _ => {
                return at823.fail("unknown field");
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
    for (k826, x827) in v.as_object().into_iter().flatten() {
        let at828 = &At::Key(at, k826);
        match k826.as_str() {
            "toolkit" => {
                check_artifact_id(x827, at828)?;
            }
            "digest" => {
                check_node_image_digest(x827, at828)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x827)), at828, "not integer")?;
                refuse(below(x827, 1), at828, "below 1")?;
            }
            "path" => {
                refuse(!(x827.is_string()), at828, "not string")?;
                refuse(chars_below(x827, 2), at828, "shorter than 2 characters")?;
                refuse(
                    chars_above(x827, 4096),
                    at828,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_node_toolkit_mount_mode(x827, at828)?;
            }
            "index" => {
                refuse(!(is_integer(x827)), at828, "not integer")?;
                refuse(below(x827, 0), at828, "below 0")?;
                refuse(above(x827, 23), at828, "above 23")?;
            }
            _ => {
                return at828.fail("unknown field");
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
    for (k829, x830) in v.as_object().into_iter().flatten() {
        let at831 = &At::Key(at, k829);
        match k829.as_str() {
            "uid" => {
                refuse(!(is_integer(x830)), at831, "not integer")?;
                refuse(below(x830, 0), at831, "below 0")?;
                refuse(above(x830, 4294967294), at831, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x830)), at831, "not integer")?;
                refuse(below(x830, 0), at831, "below 0")?;
                refuse(above(x830, 4294967294), at831, "above 4294967294")?;
            }
            _ => {
                return at831.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k832, x833) in v.as_object().into_iter().flatten() {
        let at834 = &At::Key(at, k832);
        match k832.as_str() {
            "url" => {
                refuse(!(x833.is_string()), at834, "not string")?;
                refuse(chars_below(x833, 8), at834, "shorter than 8 characters")?;
                refuse(
                    chars_above(x833, 4096),
                    at834,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x833.is_string()), at834, "not string")?;
                refuse(chars_below(x833, 8), at834, "shorter than 8 characters")?;
                refuse(
                    chars_above(x833, 1024),
                    at834,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x833.is_string()), at834, "not string")?;
                refuse(chars_below(x833, 1), at834, "shorter than 1 characters")?;
                refuse(chars_above(x833, 64), at834, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x833.is_string()), at834, "not string")?;
                refuse(chars_below(x833, 1), at834, "shorter than 1 characters")?;
                refuse(chars_above(x833, 256), at834, "longer than 256 characters")?;
            }
            "secret_access_key" => {
                refuse(!(x833.is_string()), at834, "not string")?;
                refuse(chars_below(x833, 1), at834, "shorter than 1 characters")?;
                refuse(
                    chars_above(x833, 1024),
                    at834,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x833.is_string()), at834, "not string")?;
                refuse(chars_below(x833, 1), at834, "shorter than 1 characters")?;
                refuse(
                    chars_above(x833, 4096),
                    at834,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at834.fail("unknown field");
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
    for (k835, x836) in v.as_object().into_iter().flatten() {
        let at837 = &At::Key(at, k835);
        match k835.as_str() {
            "mutation" => {
                check_node_mutation_request(x836, at837)?;
            }
            "expected_instance" => {
                check_node_instance_key(x836, at837)?;
            }
            "run" => {
                check_node_run_fence(x836, at837)?;
            }
            "update" => {
                check_update_environment_request(x836, at837)?;
            }
            _ => {
                return at837.fail("unknown field");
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
    for (k838, x839) in v.as_object().into_iter().flatten() {
        let at840 = &At::Key(at, k838);
        match k838.as_str() {
            "mutation" => {
                check_node_mutation_request(x839, at840)?;
            }
            "expected_instance" => {
                check_node_instance_key(x839, at840)?;
            }
            "run" => {
                check_node_run_fence(x839, at840)?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x839)), at840, "not integer")?;
                refuse(below(x839, 1), at840, "below 1")?;
            }
            "network" => {
                check_node_network_input(x839, at840)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x839)), at840, "not integer")?;
                refuse(below(x839, 1), at840, "below 1")?;
                refuse(above(x839, 30000), at840, "above 30000")?;
            }
            _ => {
                return at840.fail("unknown field");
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
    for (k841, x842) in v.as_object().into_iter().flatten() {
        let at843 = &At::Key(at, k841);
        match k841.as_str() {
            "tenant_id" => {
                check_tenant_id(x842, at843)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x842, at843)?;
            }
            _ => {
                return at843.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_kill_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k844, x845) in v.as_object().into_iter().flatten() {
        let at846 = &At::Key(at, k844);
        match k844.as_str() {
            "outcome" => {
                check_node_warm_kill_outcome(x845, at846)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x845, at846).is_ok())
                    + usize::from(x845.is_null());
                refuse(
                    matched != 1,
                    at846,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at846.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k847, x848) in v.as_object().into_iter().flatten() {
        let at849 = &At::Key(at, k847);
        match k847.as_str() {
            "tenant_id" => {
                check_tenant_id(x848, at849)?;
            }
            "key" => {
                check_warm_key(x848, at849)?;
            }
            _ => {
                return at849.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k850, x851) in v.as_object().into_iter().flatten() {
        let at852 = &At::Key(at, k850);
        match k850.as_str() {
            "sandboxes" => {
                refuse(!(x851.is_array()), at852, "not array")?;
                refuse(items_above(x851, 1024), at852, "more than 1024 items")?;
                for (i, x853) in x851.as_array().into_iter().flatten().enumerate() {
                    let at854 = &At::Index(at852, i);
                    check_node_warm_listed(x853, at854)?;
                }
            }
            "truncated" => {
                refuse(!(x851.is_boolean()), at852, "not boolean")?;
            }
            _ => {
                return at852.fail("unknown field");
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
    for (k855, x856) in v.as_object().into_iter().flatten() {
        let at857 = &At::Key(at, k855);
        match k855.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x856, at857)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x856)), at857, "not integer")?;
                refuse(below(x856, 0), at857, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x856.is_boolean()), at857, "not boolean")?;
            }
            _ => {
                return at857.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_spec(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k858, x859) in v.as_object().into_iter().flatten() {
        let at860 = &At::Key(at, k858);
        match k858.as_str() {
            "key" => {
                check_warm_key(x859, at860)?;
            }
            "frozen" => {
                refuse(!(x859.is_boolean()), at860, "not boolean")?;
            }
            "network_open" => {
                refuse(!(x859.is_boolean()), at860, "not boolean")?;
            }
            _ => {
                return at860.fail("unknown field");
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
    for (k861, x862) in v.as_object().into_iter().flatten() {
        let at863 = &At::Key(at, k861);
        match k861.as_str() {
            "requested_after" => {
                refuse(!(is_integer(x862)), at863, "not integer")?;
                refuse(below(x862, 0), at863, "below 0")?;
            }
            "current_revision" => {
                refuse(!(is_integer(x862)), at863, "not integer")?;
                refuse(below(x862, 0), at863, "below 0")?;
            }
            "events" => {
                refuse(!(x862.is_array()), at863, "not array")?;
                for (i, x864) in x862.as_array().into_iter().flatten().enumerate() {
                    let at865 = &At::Index(at863, i);
                    check_node_watch_event(x864, at865)?;
                }
            }
            _ => {
                return at863.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_watch_event(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    for (k866, x867) in v.as_object().into_iter().flatten() {
        let at868 = &At::Key(at, k866);
        match k866.as_str() {
            "revision" => {
                refuse(!(is_integer(x867)), at868, "not integer")?;
                refuse(below(x867, 1), at868, "below 1")?;
            }
            "node" => {
                check_node_record(x867, at868)?;
            }
            _ => {
                return at868.fail("unknown field");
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
    for (k869, x870) in v.as_object().into_iter().flatten() {
        let at871 = &At::Key(at, k869);
        match k869.as_str() {
            "restart_application" => {
                refuse(!(x870.is_boolean()), at871, "not boolean")?;
            }
            "tenant_id" => {
                check_tenant_id(x870, at871)?;
            }
            "start" => {
                check_node_start(x870, at871)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x870)), at871, "not integer")?;
                refuse(below(x870, 1), at871, "below 1")?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x870, at871)?;
            }
            "network" => {
                check_node_network_input(x870, at871)?;
            }
            "labels" => {
                refuse(!(x870.is_object()), at871, "not object")?;
                for (k872, x873) in x870.as_object().into_iter().flatten() {
                    let at874 = &At::Key(at871, k872);
                    refuse(!(x873.is_string()), at874, "not string")?;
                }
            }
            "class" => {
                check_sandbox_class(x870, at871)?;
            }
            "limits" => {
                check_sandbox_limits(x870, at871)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x870, at871)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x870, at871)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x870, at871)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x870, at871)?;
            }
            "archive_target" => {
                check_archive_target(x870, at871)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x870)), at871, "not integer")?;
                refuse(below(x870, 1), at871, "below 1")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x870, at871)?;
            }
            "env" => {
                refuse(!(x870.is_object()), at871, "not object")?;
                refuse(fields_above(x870, 128), at871, "more than 128 fields")?;
                for (k875, x876) in x870.as_object().into_iter().flatten() {
                    let at877 = &At::Key(at871, k875);
                    refuse(!(x876.is_string()), at877, "not string")?;
                    refuse(
                        chars_above(x876, 32768),
                        at877,
                        "longer than 32768 characters",
                    )?;
                }
            }
            _ => {
                return at871.fail("unknown field");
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

fn check_object_reach_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reached"), at, "missing field reached")?;
    for (k878, x879) in v.as_object().into_iter().flatten() {
        let at880 = &At::Key(at, k878);
        match k878.as_str() {
            "reached" => {
                refuse(!(x879.is_array()), at880, "not array")?;
                for (i, x881) in x879.as_array().into_iter().flatten().enumerate() {
                    let at882 = &At::Index(at880, i);
                    check_origin_object_key(x881, at882)?;
                }
            }
            _ => {
                return at880.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k883, x884) in v.as_object().into_iter().flatten() {
        let at885 = &At::Key(at, k883);
        match k883.as_str() {
            "keys" => {
                refuse(!(x884.is_array()), at885, "not array")?;
                refuse(items_above(x884, 1000), at885, "more than 1000 items")?;
                for (i, x886) in x884.as_array().into_iter().flatten().enumerate() {
                    let at887 = &At::Index(at885, i);
                    check_origin_object_key(x886, at887)?;
                }
            }
            _ => {
                return at885.fail("unknown field");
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
    for (k888, x889) in v.as_object().into_iter().flatten() {
        let at890 = &At::Key(at, k888);
        match k888.as_str() {
            "operation_id" => {
                check_operation_id(x889, at890)?;
            }
            "tenant_id" => {
                check_tenant_id(x889, at890)?;
            }
            "idempotency_key" => {
                refuse(!(x889.is_string()), at890, "not string")?;
                refuse(chars_below(x889, 1), at890, "shorter than 1 characters")?;
                refuse(chars_above(x889, 256), at890, "longer than 256 characters")?;
            }
            "request_digest" => {
                check_manifest_digest(x889, at890)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x889, at890).is_ok())
                    + usize::from(x889.is_null());
                refuse(
                    matched != 1,
                    at890,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x889, at890)?;
            }
            "requested_completion" => {
                check_requested_completion(x889, at890)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x889, at890).is_ok())
                    + usize::from(x889.is_null());
                refuse(
                    matched != 1,
                    at890,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x889, at890).is_ok())
                    + usize::from(x889.is_null());
                refuse(
                    matched != 1,
                    at890,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x889.is_array()), at890, "not array")?;
                for (i, x891) in x889.as_array().into_iter().flatten().enumerate() {
                    let at892 = &At::Index(at890, i);
                    check_internal_operation_child(x891, at892)?;
                }
            }
            "deadline" => {
                refuse(
                    !(is_integer(x889) || x889.is_null()),
                    at890,
                    "not integer or null",
                )?;
            }
            _ => {
                return at890.fail("unknown field");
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
    for (k893, x894) in v.as_object().into_iter().flatten() {
        let at895 = &At::Key(at, k893);
        match k893.as_str() {
            "global_revision" => {
                refuse(!(is_integer(x894)), at895, "not integer")?;
                refuse(below(x894, 1), at895, "below 1")?;
            }
            "operation" => {
                check_internal_operation_view(x894, at895)?;
            }
            _ => {
                return at895.fail("unknown field");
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
    for (k896, x897) in v.as_object().into_iter().flatten() {
        let at898 = &At::Key(at, k896);
        match k896.as_str() {
            "current_revision" => {
                refuse(!(is_integer(x897)), at898, "not integer")?;
                refuse(below(x897, 0), at898, "below 0")?;
            }
            "events" => {
                refuse(!(x897.is_array()), at898, "not array")?;
                for (i, x899) in x897.as_array().into_iter().flatten().enumerate() {
                    let at900 = &At::Index(at898, i);
                    check_operation_event(x899, at900)?;
                }
            }
            _ => {
                return at898.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_failure_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k901, x902) in v.as_object().into_iter().flatten() {
        let at903 = &At::Key(at, k901);
        match k901.as_str() {
            "error" => {
                check_internal_error(x902, at903)?;
            }
            _ => {
                return at903.fail("unknown field");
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
    for (k904, x905) in v.as_object().into_iter().flatten() {
        let at906 = &At::Key(at, k904);
        match k904.as_str() {
            "operation_id" => {
                check_operation_id(x905, at906)?;
            }
            "holder" => {
                refuse(!(x905.is_string()), at906, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x905)), at906, "not integer")?;
                refuse(below(x905, 1), at906, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x905)), at906, "not integer")?;
            }
            _ => {
                return at906.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_lease_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "ttl_secs"), at, "missing field ttl_secs")?;
    for (k907, x908) in v.as_object().into_iter().flatten() {
        let at909 = &At::Key(at, k907);
        match k907.as_str() {
            "holder" => {
                refuse(!(x908.is_string()), at909, "not string")?;
                refuse(chars_below(x908, 1), at909, "shorter than 1 characters")?;
                refuse(chars_above(x908, 256), at909, "longer than 256 characters")?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x908)), at909, "not integer")?;
                refuse(below(x908, 1), at909, "below 1")?;
                refuse(above(x908, 3600), at909, "above 3600")?;
            }
            _ => {
                return at909.fail("unknown field");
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
    for (k910, x911) in v.as_object().into_iter().flatten() {
        let at912 = &At::Key(at, k910);
        match k910.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x911)), at912, "not integer")?;
                refuse(below(x911, 1), at912, "below 1")?;
            }
            "holder" => {
                refuse(!(x911.is_string()), at912, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x911)), at912, "not integer")?;
                refuse(below(x911, 1), at912, "below 1")?;
            }
            "status" => {
                check_operation_status(x911, at912)?;
            }
            "phase" => {
                check_operation_phase(x911, at912)?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x911, at912).is_ok())
                    + usize::from(x911.is_null());
                refuse(
                    matched != 1,
                    at912,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x911, at912).is_ok())
                    + usize::from(x911.is_null());
                refuse(
                    matched != 1,
                    at912,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x911.is_array()), at912, "not array")?;
                for (i, x913) in x911.as_array().into_iter().flatten().enumerate() {
                    let at914 = &At::Index(at912, i);
                    check_internal_operation_child(x913, at914)?;
                }
            }
            "result" => {
                refuse(
                    !(x911.is_object() || x911.is_null()),
                    at912,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x911, at912).is_ok())
                    + usize::from(x911.is_null());
                refuse(
                    matched != 1,
                    at912,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at912.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k915, x916) in v.as_object().into_iter().flatten() {
        let at917 = &At::Key(at, k915);
        match k915.as_str() {
            "copies" => {
                refuse(!(x916.is_array()), at917, "not array")?;
                for (i, x918) in x916.as_array().into_iter().flatten().enumerate() {
                    let at919 = &At::Index(at917, i);
                    check_origin_copies_answer_copies_item(x918, at919)?;
                }
            }
            _ => {
                return at917.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer_copies_item(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    for (k920, x921) in v.as_object().into_iter().flatten() {
        let at922 = &At::Key(at, k920);
        match k920.as_str() {
            "name" => {
                refuse(!(x921.is_string()), at922, "not string")?;
            }
            "copy" => {
                refuse(
                    !(x921.is_string() || x921.is_null()),
                    at922,
                    "not string or null",
                )?;
            }
            _ => {
                return at922.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k923, x924) in v.as_object().into_iter().flatten() {
        let at925 = &At::Key(at, k923);
        match k923.as_str() {
            "names" => {
                refuse(!(x924.is_array()), at925, "not array")?;
                refuse(items_below(x924, 1), at925, "fewer than 1 items")?;
                refuse(items_above(x924, 4096), at925, "more than 4096 items")?;
                refuse(!unique(x924), at925, "items repeat")?;
                for (i, x926) in x924.as_array().into_iter().flatten().enumerate() {
                    let at927 = &At::Index(at925, i);
                    refuse(!(x926.is_string()), at927, "not string")?;
                    refuse(chars_below(x926, 1), at927, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at925.fail("unknown field");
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
    for (k928, x929) in v.as_object().into_iter().flatten() {
        let at930 = &At::Key(at, k928);
        match k928.as_str() {
            "root" => {
                check_blob_digest(x929, at930)?;
            }
            "holders" => {
                refuse(!(x929.is_array()), at930, "not array")?;
                refuse(items_below(x929, 1), at930, "fewer than 1 items")?;
                refuse(items_above(x929, 16), at930, "more than 16 items")?;
                refuse(!unique(x929), at930, "items repeat")?;
                for (i, x931) in x929.as_array().into_iter().flatten().enumerate() {
                    let at932 = &At::Index(at930, i);
                    check_node_instance_key(x931, at932)?;
                }
            }
            _ => {
                return at930.fail("unknown field");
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
    for (k933, x934) in v.as_object().into_iter().flatten() {
        let at935 = &At::Key(at, k933);
        match k933.as_str() {
            "instance" => {
                check_node_instance_key(x934, at935)?;
            }
            "endpoint_id" => {
                refuse(!(x934.is_string()), at935, "not string")?;
                refuse(chars_below(x934, 1), at935, "shorter than 1 characters")?;
                refuse(chars_above(x934, 256), at935, "longer than 256 characters")?;
            }
            "direct_addresses" => {
                refuse(!(x934.is_array()), at935, "not array")?;
                refuse(items_above(x934, 32), at935, "more than 32 items")?;
                for (i, x936) in x934.as_array().into_iter().flatten().enumerate() {
                    let at937 = &At::Index(at935, i);
                    refuse(!(x936.is_string()), at937, "not string")?;
                }
            }
            _ => {
                return at935.fail("unknown field");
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
    for (k938, x939) in v.as_object().into_iter().flatten() {
        let at940 = &At::Key(at, k938);
        match k938.as_str() {
            "kind" => {
                refuse(!(x939.is_string()), at940, "not string")?;
                refuse(
                    !(matches!(x939.as_str(), Some("pending"))),
                    at940,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x939, at940)?;
            }
            "tenancy" => {
                check_tenancy(x939, at940)?;
            }
            "operation_id" => {
                check_operation_id(x939, at940)?;
            }
            _ => {
                return at940.fail("unknown field");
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
    for (k941, x942) in v.as_object().into_iter().flatten() {
        let at943 = &At::Key(at, k941);
        match k941.as_str() {
            "artifact_id" => {
                check_artifact_id(x942, at943)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x942, at943)?;
            }
            "source" => {
                check_node_instance_key(x942, at943)?;
            }
            "resume_mode" => {
                check_resume_mode(x942, at943)?;
            }
            "operation_id" => {
                check_operation_id(x942, at943)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x942)), at943, "not integer")?;
            }
            "assigned_at" => {
                refuse(!(is_integer(x942)), at943, "not integer")?;
            }
            _ => {
                return at943.fail("unknown field");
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
    for (k944, x945) in v.as_object().into_iter().flatten() {
        let at946 = &At::Key(at, k944);
        match k944.as_str() {
            "role" => {
                check_published_image_role(x945, at946)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x945, at946)?;
            }
            "filesystem" => {
                check_template_filesystem(x945, at946)?;
            }
            "object_compression" => {
                let matched = usize::from(check_object_compression(x945, at946).is_ok())
                    + usize::from(x945.is_null());
                refuse(
                    matched != 1,
                    at946,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at946.fail("unknown field");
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
    for (k947, x948) in v.as_object().into_iter().flatten() {
        let at949 = &At::Key(at, k947);
        match k947.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x948, at949)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x948, at949)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x948)), at949, "not integer")?;
                refuse(below(x948, 1), at949, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x948)), at949, "not integer")?;
                refuse(below(x948, 128), at949, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x948, at949)?;
            }
            _ => {
                return at949.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k950, x951) in v.as_object().into_iter().flatten() {
        let at952 = &At::Key(at, k950);
        match k950.as_str() {
            "digest" => {
                check_node_image_digest(x951, at952)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x951)), at952, "not integer")?;
                refuse(below(x951, 1), at952, "below 1")?;
            }
            _ => {
                return at952.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    for (k953, x954) in v.as_object().into_iter().flatten() {
        let at955 = &At::Key(at, k953);
        match k953.as_str() {
            "toolkits" => {
                refuse(!(x954.is_array()), at955, "not array")?;
                for (i, x956) in x954.as_array().into_iter().flatten().enumerate() {
                    let at957 = &At::Index(at955, i);
                    check_pushed_toolkit(x956, at957)?;
                }
            }
            _ => {
                return at955.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_qualified_remote_memory_backends(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 1), at, "more than 1 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x958) in v.as_array().into_iter().flatten().enumerate() {
        let at959 = &At::Index(at, i);
        check_remote_memory_backend(x958, at959)?;
    }
    Ok(())
}

fn check_qualified_rootfs_realizations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 2), at, "more than 2 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x960) in v.as_array().into_iter().flatten().enumerate() {
        let at961 = &At::Index(at, i);
        check_rootfs_realization(x960, at961)?;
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
    for (k962, x963) in v.as_object().into_iter().flatten() {
        let at964 = &At::Key(at, k962);
        match k962.as_str() {
            "publication_root" => {
                refuse(!(x963.is_boolean()), at964, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x963.is_boolean()), at964, "not boolean")?;
            }
            "manifest_digest" => {
                refuse(!(x963.is_string()), at964, "not string")?;
                refuse(!fits(&RE_1, x963), at964, "does not match ^[0-9a-f]{64}$")?;
            }
            "providers" => {
                refuse(!(x963.is_array()), at964, "not array")?;
                refuse(items_above(x963, 8), at964, "more than 8 items")?;
                for (i, x965) in x963.as_array().into_iter().flatten().enumerate() {
                    let at966 = &At::Index(at964, i);
                    check_range_provider_hint(x965, at966)?;
                }
            }
            "partial" => {
                refuse(!(x963.is_boolean()), at964, "not boolean")?;
                refuse(!(x963.as_bool() == Some(true)), at964, "not true")?;
            }
            _ => {
                return at964.fail("unknown field");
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
    for (k967, x968) in v.as_object().into_iter().flatten() {
        let at969 = &At::Key(at, k967);
        match k967.as_str() {
            "publication_root" => {
                refuse(!(x968.is_boolean()), at969, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x968.is_boolean()), at969, "not boolean")?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x968, at969).is_ok())
                    + usize::from(x968.is_null());
                refuse(
                    matched != 1,
                    at969,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                refuse(!(x968.is_string()), at969, "not string")?;
                refuse(!fits(&RE_1, x968), at969, "does not match ^[0-9a-f]{64}$")?;
            }
            "tenant_id" => {
                let matched =
                    usize::from(check_tenant_id(x968, at969).is_ok()) + usize::from(x968.is_null());
                refuse(
                    matched != 1,
                    at969,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "blob" => {
                refuse(!(x968.is_string()), at969, "not string")?;
                refuse(chars_below(x968, 1), at969, "shorter than 1 characters")?;
                refuse(chars_above(x968, 240), at969, "longer than 240 characters")?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x968, at969).is_ok())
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
    for (k970, x971) in v.as_object().into_iter().flatten() {
        let at972 = &At::Key(at, k970);
        match k970.as_str() {
            "consumer_endpoint" => {
                refuse(!(x971.is_string()), at972, "not string")?;
                refuse(chars_below(x971, 1), at972, "shorter than 1 characters")?;
                refuse(chars_above(x971, 256), at972, "longer than 256 characters")?;
            }
            "member_cursor" => {
                refuse(
                    !(x971.is_string() || x971.is_null()),
                    at972,
                    "not string or null",
                )?;
                refuse(chars_above(x971, 256), at972, "longer than 256 characters")?;
            }
            "interests" => {
                refuse(!(x971.is_array()), at972, "not array")?;
                refuse(items_above(x971, 64), at972, "more than 64 items")?;
                for (i, x973) in x971.as_array().into_iter().flatten().enumerate() {
                    let at974 = &At::Index(at972, i);
                    check_range_discovery_interest(x973, at974)?;
                }
            }
            _ => {
                return at972.fail("unknown field");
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
    for (k975, x976) in v.as_object().into_iter().flatten() {
        let at977 = &At::Key(at, k975);
        match k975.as_str() {
            "members" => {
                refuse(!(x976.is_array()), at977, "not array")?;
                refuse(items_above(x976, 256), at977, "more than 256 items")?;
                for (i, x978) in x976.as_array().into_iter().flatten().enumerate() {
                    let at979 = &At::Index(at977, i);
                    check_range_peer_member(x978, at979)?;
                }
            }
            "next_member_cursor" => {
                refuse(
                    !(x976.is_string() || x976.is_null()),
                    at977,
                    "not string or null",
                )?;
                refuse(chars_above(x976, 256), at977, "longer than 256 characters")?;
            }
            "interests" => {
                refuse(!(x976.is_array()), at977, "not array")?;
                refuse(items_above(x976, 64), at977, "more than 64 items")?;
                for (i, x980) in x976.as_array().into_iter().flatten().enumerate() {
                    let at981 = &At::Index(at977, i);
                    check_range_discovery_coverage(x980, at981)?;
                }
            }
            _ => {
                return at977.fail("unknown field");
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
    for (k982, x983) in v.as_object().into_iter().flatten() {
        let at984 = &At::Key(at, k982);
        match k982.as_str() {
            "identity" => {
                check_artifact_provider_identity(x983, at984)?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x983)), at984, "not integer")?;
                refuse(below(x983, 0), at984, "below 0")?;
            }
            _ => {
                return at984.fail("unknown field");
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
    for (k985, x986) in v.as_object().into_iter().flatten() {
        let at987 = &At::Key(at, k985);
        match k985.as_str() {
            "identity" => {
                check_artifact_provider_identity(x986, at987)?;
            }
            "direct_addresses" => {
                refuse(!(x986.is_array()), at987, "not array")?;
                refuse(items_above(x986, 32), at987, "more than 32 items")?;
                for (i, x988) in x986.as_array().into_iter().flatten().enumerate() {
                    let at989 = &At::Index(at987, i);
                    refuse(!(x988.is_string()), at989, "not string")?;
                }
            }
            "generation" => {
                refuse(!(x986.is_string()), at987, "not string")?;
                refuse(
                    !fits(&RE_18, x986),
                    at987,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "sequence" => {
                refuse(!(x986.is_string()), at987, "not string")?;
                refuse(
                    !fits(&RE_18, x986),
                    at987,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "available_read_permits" => {
                refuse(!(is_integer(x986)), at987, "not integer")?;
                refuse(below(x986, 0), at987, "below 0")?;
            }
            "available_buffer_bytes" => {
                refuse(!(is_integer(x986)), at987, "not integer")?;
                refuse(below(x986, 0), at987, "below 0")?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x986)), at987, "not integer")?;
                refuse(below(x986, 0), at987, "below 0")?;
            }
            _ => {
                return at987.fail("unknown field");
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
    for (k990, x991) in v.as_object().into_iter().flatten() {
        let at992 = &At::Key(at, k990);
        match k990.as_str() {
            "artifact_id" => {
                check_artifact_id(x991, at992)?;
            }
            "kind" => {
                check_artifact_kind(x991, at992)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x991, at992)?;
            }
            "tenant_id" => {
                check_tenant_id(x991, at992)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x991.is_string()), at992, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x991.is_string()), at992, "not string")?;
                refuse(chars_below(x991, 1), at992, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x991, at992)?;
            }
            "agent_wire" => {
                check_agent_wire(x991, at992)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x991, at992).is_ok())
                    + usize::from(x991.is_null());
                refuse(
                    matched != 1,
                    at992,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x991, at992)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x991) || x991.is_null()),
                    at992,
                    "not integer or null",
                )?;
                refuse(below(x991, 1), at992, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x991) || x991.is_null()),
                    at992,
                    "not integer or null",
                )?;
                refuse(below(x991, 1), at992, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x991) || x991.is_null()),
                    at992,
                    "not integer or null",
                )?;
                refuse(below(x991, 1), at992, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x991)), at992, "not integer")?;
                refuse(below(x991, 1), at992, "below 1")?;
            }
            "object_url" => {
                refuse(!(x991.is_string()), at992, "not string")?;
            }
            "object_access_expires_at" => {
                refuse(!(is_integer(x991)), at992, "not integer")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x991, at992).is_ok())
                    + usize::from(x991.is_null());
                refuse(
                    matched != 1,
                    at992,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x991, at992).is_ok())
                    + usize::from(x991.is_null());
                refuse(
                    matched != 1,
                    at992,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holders" => {
                refuse(!(x991.is_array()), at992, "not array")?;
                refuse(items_above(x991, 8), at992, "more than 8 items")?;
                for (i, x993) in x991.as_array().into_iter().flatten().enumerate() {
                    let at994 = &At::Index(at992, i);
                    check_peer_holder(x993, at994)?;
                }
            }
            _ => {
                return at992.fail("unknown field");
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
    for (k995, x996) in v.as_object().into_iter().flatten() {
        let at997 = &At::Key(at, k995);
        match k995.as_str() {
            "cell_id" => {
                refuse(!(x996.is_string()), at997, "not string")?;
            }
            "holder" => {
                refuse(!(x996.is_string()), at997, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x996)), at997, "not integer")?;
                refuse(below(x996, 1), at997, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x996)), at997, "not integer")?;
            }
            "observer_resumed_at" => {
                refuse(!(is_integer(x996)), at997, "not integer")?;
            }
            _ => {
                return at997.fail("unknown field");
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
    for (k998, x999) in v.as_object().into_iter().flatten() {
        let at1000 = &At::Key(at, k998);
        match k998.as_str() {
            "holder" => {
                refuse(!(x999.is_string()), at1000, "not string")?;
            }
            "lease_ttl_secs" => {
                refuse(!(is_integer(x999)), at1000, "not integer")?;
                refuse(below(x999, 1), at1000, "below 1")?;
                refuse(above(x999, 300), at1000, "above 300")?;
            }
            _ => {
                return at1000.fail("unknown field");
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
    for (k1001, x1002) in v.as_object().into_iter().flatten() {
        let at1003 = &At::Key(at, k1001);
        match k1001.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1002, at1003)?;
            }
            "tenancy" => {
                check_tenancy(x1002, at1003)?;
            }
            "operation_id" => {
                check_operation_id(x1002, at1003)?;
            }
            _ => {
                return at1003.fail("unknown field");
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
    for (k1004, x1005) in v.as_object().into_iter().flatten() {
        let at1006 = &At::Key(at, k1004);
        match k1004.as_str() {
            "artifact_id" => {
                check_artifact_id(x1005, at1006)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1005, at1006)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1005.is_string()), at1006, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1005.is_string()), at1006, "not string")?;
                refuse(chars_below(x1005, 1), at1006, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1005, at1006)?;
            }
            "agent_wire" => {
                check_agent_wire(x1005, at1006)?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1005, at1006)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1005)), at1006, "not integer")?;
                refuse(below(x1005, 1), at1006, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1005)), at1006, "not integer")?;
                refuse(below(x1005, 1), at1006, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1005)), at1006, "not integer")?;
                refuse(below(x1005, 1), at1006, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1005)), at1006, "not integer")?;
                refuse(below(x1005, 1), at1006, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1005.is_string()), at1006, "not string")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1005, at1006).is_ok())
                    + usize::from(x1005.is_null());
                refuse(
                    matched != 1,
                    at1006,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1005, at1006).is_ok())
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
    for (k1007, x1008) in v.as_object().into_iter().flatten() {
        let at1009 = &At::Key(at, k1007);
        match k1007.as_str() {
            "runtime" => {
                refuse(!(x1008.is_object()), at1009, "not object")?;
            }
            "artifact_id" => {
                check_artifact_id(x1008, at1009)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1008, at1009)?;
            }
            "origin" => {
                refuse(!(x1008.is_string()), at1009, "not string")?;
                refuse(chars_below(x1008, 1), at1009, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1008, 128),
                    at1009,
                    "longer than 128 characters",
                )?;
            }
            "backend" => {
                check_node_backend(x1008, at1009)?;
            }
            "startups" => {
                refuse(!(x1008.is_array()), at1009, "not array")?;
                refuse(items_above(x1008, 8), at1009, "more than 8 items")?;
                for (i, x1010) in x1008.as_array().into_iter().flatten().enumerate() {
                    let at1011 = &At::Index(at1009, i);
                    check_registered_startup_ref(x1010, at1011)?;
                }
            }
            "level" => {
                check_distribution_level(x1008, at1009)?;
            }
            "flat_disk" => {
                refuse(!(x1008.is_boolean()), at1009, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1008.is_boolean()), at1009, "not boolean")?;
            }
            "tools" => {
                check_tools_image(x1008, at1009)?;
            }
            "kernel" => {
                check_tools_kernel(x1008, at1009)?;
            }
            _ => {
                return at1009.fail("unknown field");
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
    for (i, x1012) in v.as_array().into_iter().flatten().enumerate() {
        let at1013 = &At::Index(at, i);
        check_remote_memory_backend(x1012, at1013)?;
    }
    Ok(())
}

fn check_remote_source_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "allowed"), at, "missing field allowed")?;
    for (k1014, x1015) in v.as_object().into_iter().flatten() {
        let at1016 = &At::Key(at, k1014);
        match k1014.as_str() {
            "kind" => {
                refuse(!(x1015.is_string()), at1016, "not string")?;
                refuse(
                    !(matches!(x1015.as_str(), Some("remote"))),
                    at1016,
                    "not a value of the enumeration",
                )?;
            }
            "allowed" => {
                refuse(!(x1015.is_array()), at1016, "not array")?;
                refuse(items_below(x1015, 1), at1016, "fewer than 1 items")?;
                refuse(items_above(x1015, 5), at1016, "more than 5 items")?;
                for (i, x1017) in x1015.as_array().into_iter().flatten().enumerate() {
                    let at1018 = &At::Index(at1016, i);
                    check_source_class(x1017, at1018)?;
                }
            }
            _ => {
                return at1016.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_replica_commit_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1019, x1020) in v.as_object().into_iter().flatten() {
        let at1021 = &At::Key(at, k1019);
        match k1019.as_str() {
            "outcome" => {
                check_replica_commit_outcome(x1020, at1021)?;
            }
            _ => {
                return at1021.fail("unknown field");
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
    for (k1022, x1023) in v.as_object().into_iter().flatten() {
        let at1024 = &At::Key(at, k1022);
        match k1022.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1023, at1024)?;
            }
            "tenancy" => {
                check_tenancy(x1023, at1024)?;
            }
            "round" => {
                refuse(!(is_integer(x1023)), at1024, "not integer")?;
                refuse(below(x1023, 1), at1024, "below 1")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x1023, at1024)?;
            }
            "artifact" => {
                check_archive_artifact(x1023, at1024)?;
            }
            "resume_mode" => {
                check_resume_mode(x1023, at1024)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x1023, at1024)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x1023)), at1024, "not integer")?;
            }
            _ => {
                return at1024.fail("unknown field");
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
    for (k1025, x1026) in v.as_object().into_iter().flatten() {
        let at1027 = &At::Key(at, k1025);
        match k1025.as_str() {
            "outcome" => {
                check_replica_release_outcome(x1026, at1027)?;
            }
            _ => {
                return at1027.fail("unknown field");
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
    for (k1028, x1029) in v.as_object().into_iter().flatten() {
        let at1030 = &At::Key(at, k1028);
        match k1028.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1029, at1030)?;
            }
            "tenancy" => {
                check_tenancy(x1029, at1030)?;
            }
            _ => {
                return at1030.fail("unknown field");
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
    for (k1031, x1032) in v.as_object().into_iter().flatten() {
        let at1033 = &At::Key(at, k1031);
        match k1031.as_str() {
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
            _ => {
                return at1033.fail("unknown field");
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
    for (k1034, x1035) in v.as_object().into_iter().flatten() {
        let at1036 = &At::Key(at, k1034);
        match k1034.as_str() {
            "operation_id" => {
                refuse(!(x1035.is_string()), at1036, "not string")?;
                refuse(!fits(&RE_5, x1035), at1036, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1035.is_string()), at1036, "not string")?;
                refuse(!fits(&RE_5, x1035), at1036, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1035)), at1036, "not integer")?;
                refuse(below(x1035, 0), at1036, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x1035)), at1036, "not integer")?;
                refuse(below(x1035, 0), at1036, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1035)), at1036, "not integer")?;
                refuse(below(x1035, 100), at1036, "below 100")?;
                refuse(above(x1035, 1860000), at1036, "above 1860000")?;
            }
            _ => {
                return at1036.fail("unknown field");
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
    for (k1037, x1038) in v.as_object().into_iter().flatten() {
        let at1039 = &At::Key(at, k1037);
        match k1037.as_str() {
            "family" => {
                refuse(!(x1038.is_string()), at1039, "not string")?;
                refuse(chars_below(x1038, 1), at1039, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1038, 512),
                    at1039,
                    "longer than 512 characters",
                )?;
            }
            "revision" => {
                refuse(!(is_integer(x1038)), at1039, "not integer")?;
                refuse(below(x1038, 0), at1039, "below 0")?;
            }
            "virt" => {
                check_virt(x1038, at1039)?;
            }
            _ => {
                return at1039.fail("unknown field");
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
    for (k1040, x1041) in v.as_object().into_iter().flatten() {
        let at1042 = &At::Key(at, k1040);
        match k1040.as_str() {
            "command" => {
                refuse(!(x1041.is_string()), at1042, "not string")?;
                refuse(
                    !(matches!(x1041.as_str(), Some("resume"))),
                    at1042,
                    "not a value of the enumeration",
                )?;
            }
            "expect_artifact_id" => {
                check_artifact_id(x1041, at1042)?;
            }
            "expect_tenancy" => {
                check_tenancy(x1041, at1042)?;
            }
            "target" => {
                check_node_instance_key(x1041, at1042)?;
            }
            "operation_id" => {
                check_operation_id(x1041, at1042)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1041)), at1042, "not integer")?;
            }
            "replica_of" => {
                check_node_instance_key(x1041, at1042)?;
            }
            _ => {
                return at1042.fail("unknown field");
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
    for (k1043, x1044) in v.as_object().into_iter().flatten() {
        let at1045 = &At::Key(at, k1043);
        match k1043.as_str() {
            "command" => {
                refuse(!(x1044.is_string()), at1045, "not string")?;
                refuse(
                    !(matches!(x1044.as_str(), Some("revert"))),
                    at1045,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1044, at1045)?;
            }
            "tenancy" => {
                check_tenancy(x1044, at1045)?;
            }
            "operation_id" => {
                check_operation_id(x1044, at1045)?;
            }
            _ => {
                return at1045.fail("unknown field");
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
    for (k1046, x1047) in v.as_object().into_iter().flatten() {
        let at1048 = &At::Key(at, k1046);
        match k1046.as_str() {
            "layers" => {
                refuse(!(is_integer(x1047)), at1048, "not integer")?;
                refuse(below(x1047, 0), at1048, "below 0")?;
            }
            "image" => {
                check_blob_digest(x1047, at1048)?;
            }
            "image_size" => {
                refuse(!(is_integer(x1047)), at1048, "not integer")?;
                refuse(below(x1047, 1), at1048, "below 1")?;
            }
            _ => {
                return at1048.fail("unknown field");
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
    for (k1049, x1050) in v.as_object().into_iter().flatten() {
        let at1051 = &At::Key(at, k1049);
        match k1049.as_str() {
            "document_digest" => {
                check_manifest_digest(x1050, at1051)?;
            }
            _ => {
                return at1051.fail("unknown field");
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
    for (i, x1052) in v.as_array().into_iter().flatten().enumerate() {
        let at1053 = &At::Index(at, i);
        check_rootfs_realization(x1052, at1053)?;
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
    for (k1054, x1055) in v.as_object().into_iter().flatten() {
        let at1056 = &At::Key(at, k1054);
        match k1054.as_str() {
            "anchors" => {
                refuse(!(x1055.is_array()), at1056, "not array")?;
                for (i, x1057) in x1055.as_array().into_iter().flatten().enumerate() {
                    let at1058 = &At::Index(at1056, i);
                    check_sandbox_anchor(x1057, at1058)?;
                }
            }
            _ => {
                return at1056.fail("unknown field");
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
    for (k1059, x1060) in v.as_object().into_iter().flatten() {
        let at1061 = &At::Key(at, k1059);
        match k1059.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1060, at1061)?;
            }
            "samples" => {
                refuse(!(x1060.is_array()), at1061, "not array")?;
                for (i, x1062) in x1060.as_array().into_iter().flatten().enumerate() {
                    let at1063 = &At::Index(at1061, i);
                    check_sandbox_diagnostics_sample(x1062, at1063)?;
                }
            }
            "truncated" => {
                refuse(!(x1060.is_boolean()), at1061, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x1060.is_array()), at1061, "not array")?;
                for (i, x1064) in x1060.as_array().into_iter().flatten().enumerate() {
                    let at1065 = &At::Index(at1061, i);
                    check_sandbox_sentry_report(x1064, at1065)?;
                }
            }
            _ => {
                return at1061.fail("unknown field");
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
    for (k1066, x1067) in v.as_object().into_iter().flatten() {
        let at1068 = &At::Key(at, k1066);
        match k1066.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1067)), at1068, "not integer")?;
                refuse(below(x1067, 1), at1068, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1067)), at1068, "not integer")?;
                refuse(below(x1067, 1), at1068, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1067)), at1068, "not integer")?;
                refuse(below(x1067, 1), at1068, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x1067, at1068)?;
            }
            "template_ref" => {
                refuse(!(x1067.is_string()), at1068, "not string")?;
            }
            _ => {
                return at1068.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k1069, x1070) in v.as_object().into_iter().flatten() {
        let at1071 = &At::Key(at, k1069);
        match k1069.as_str() {
            "enabled" => {
                refuse(!(x1070.is_boolean()), at1071, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x1070)), at1071, "not integer")?;
                refuse(below(x1070, 1), at1071, "below 1")?;
                refuse(above(x1070, 60), at1071, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x1070)), at1071, "not integer")?;
                refuse(below(x1070, 1), at1071, "below 1")?;
                refuse(above(x1070, 32), at1071, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x1070)), at1071, "not integer")?;
                refuse(below(x1070, 0), at1071, "below 0")?;
                refuse(above(x1070, 100), at1071, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x1070.is_boolean()), at1071, "not boolean")?;
            }
            _ => {
                return at1071.fail("unknown field");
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
    for (k1072, x1073) in v.as_object().into_iter().flatten() {
        let at1074 = &At::Key(at, k1072);
        match k1072.as_str() {
            "execution_id" => {
                refuse(!(x1073.is_string()), at1074, "not string")?;
                refuse(!fits(&RE_5, x1073), at1074, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1073)), at1074, "not integer")?;
                refuse(below(x1073, 0), at1074, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x1073, at1074)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x1073, at1074)?;
            }
            _ => {
                return at1074.fail("unknown field");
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
    for (k1075, x1076) in v.as_object().into_iter().flatten() {
        let at1077 = &At::Key(at, k1075);
        match k1075.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x1076)), at1077, "not integer")?;
                refuse(below(x1076, 0), at1077, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x1076.is_number()), at1077, "not number")?;
                refuse(below(x1076, 0), at1077, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x1076)), at1077, "not integer")?;
                refuse(below(x1076, 0), at1077, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x1076)), at1077, "not integer")?;
                refuse(below(x1076, 0), at1077, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x1076)), at1077, "not integer")?;
                refuse(below(x1076, 0), at1077, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x1076)), at1077, "not integer")?;
                refuse(below(x1076, 0), at1077, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x1076)), at1077, "not integer")?;
                refuse(below(x1076, 0), at1077, "below 0")?;
            }
            _ => {
                return at1077.fail("unknown field");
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
    for (k1078, x1079) in v.as_object().into_iter().flatten() {
        let at1080 = &At::Key(at, k1078);
        match k1078.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x1079)), at1080, "not integer")?;
                refuse(below(x1079, 0), at1080, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x1079)), at1080, "not integer")?;
                refuse(below(x1079, 0), at1080, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x1079)), at1080, "not integer")?;
                refuse(below(x1079, 0), at1080, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x1079)), at1080, "not integer")?;
                refuse(below(x1079, 0), at1080, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x1079)), at1080, "not integer")?;
                refuse(below(x1079, 0), at1080, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x1079)), at1080, "not integer")?;
                refuse(below(x1079, 0), at1080, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x1079.is_array()), at1080, "not array")?;
                refuse(items_above(x1079, 32), at1080, "more than 32 items")?;
                for (i, x1081) in x1079.as_array().into_iter().flatten().enumerate() {
                    let at1082 = &At::Index(at1080, i);
                    check_guest_oom_kill(x1081, at1082)?;
                }
            }
            "supervised" => {
                refuse(!(x1079.is_array()), at1080, "not array")?;
                refuse(items_above(x1079, 32), at1080, "more than 32 items")?;
                for (i, x1083) in x1079.as_array().into_iter().flatten().enumerate() {
                    let at1084 = &At::Index(at1080, i);
                    check_guest_supervised_command(x1083, at1084)?;
                }
            }
            "hooks" => {
                refuse(!(x1079.is_array()), at1080, "not array")?;
                refuse(items_above(x1079, 2), at1080, "more than 2 items")?;
                for (i, x1085) in x1079.as_array().into_iter().flatten().enumerate() {
                    let at1086 = &At::Index(at1080, i);
                    check_guest_hook_run(x1085, at1086)?;
                }
            }
            _ => {
                return at1080.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k1087, x1088) in v.as_object().into_iter().flatten() {
        let at1089 = &At::Key(at, k1087);
        match k1087.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x1088)), at1089, "not integer")?;
                refuse(below(x1088, 0), at1089, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x1088)), at1089, "not integer")?;
                refuse(below(x1088, 0), at1089, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x1088)), at1089, "not integer")?;
                refuse(below(x1088, 0), at1089, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x1088)), at1089, "not integer")?;
                refuse(below(x1088, 0), at1089, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x1088)), at1089, "not integer")?;
                refuse(below(x1088, 0), at1089, "below 0")?;
            }
            _ => {
                return at1089.fail("unknown field");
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
    for (k1090, x1091) in v.as_object().into_iter().flatten() {
        let at1092 = &At::Key(at, k1090);
        match k1090.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x1091, at1092).is_ok())
                    + usize::from(x1091.is_null());
                refuse(
                    matched != 1,
                    at1092,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x1091, at1092).is_ok())
                    + usize::from(x1091.is_null());
                refuse(
                    matched != 1,
                    at1092,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1092.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k1093, x1094) in v.as_object().into_iter().flatten() {
        let at1095 = &At::Key(at, k1093);
        match k1093.as_str() {
            "early_kill" => {
                refuse(!(x1094.is_boolean()), at1095, "not boolean")?;
            }
            _ => {
                return at1095.fail("unknown field");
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
    for (k1096, x1097) in v.as_object().into_iter().flatten() {
        let at1098 = &At::Key(at, k1096);
        match k1096.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x1097)), at1098, "not integer")?;
                refuse(below(x1097, 0), at1098, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x1097)), at1098, "not integer")?;
                refuse(below(x1097, 0), at1098, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x1097)), at1098, "not integer")?;
                refuse(below(x1097, 0), at1098, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x1097)), at1098, "not integer")?;
                refuse(below(x1097, 0), at1098, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x1097)), at1098, "not integer")?;
                refuse(below(x1097, 0), at1098, "below 0")?;
            }
            _ => {
                return at1098.fail("unknown field");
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
    for (k1099, x1100) in v.as_object().into_iter().flatten() {
        let at1101 = &At::Key(at, k1099);
        match k1099.as_str() {
            "template_ref" => {
                refuse(!(x1100.is_string()), at1101, "not string")?;
                refuse(chars_below(x1100, 1), at1101, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1100, 256),
                    at1101,
                    "longer than 256 characters",
                )?;
            }
            "tools_image" => {
                check_node_image_digest(x1100, at1101)?;
            }
            "backend" => {
                check_node_backend(x1100, at1101)?;
            }
            "cpu_template" => {
                refuse(!(x1100.is_string()), at1101, "not string")?;
                refuse(chars_below(x1100, 1), at1101, "shorter than 1 characters")?;
            }
            "resources" => {
                check_resource_request(x1100, at1101)?;
            }
            "class" => {
                check_sandbox_class(x1100, at1101)?;
            }
            "limits" => {
                check_sandbox_limits(x1100, at1101)?;
            }
            "labels" => {
                refuse(!(x1100.is_object()), at1101, "not object")?;
                for (k1102, x1103) in x1100.as_object().into_iter().flatten() {
                    let at1104 = &At::Key(at1101, k1102);
                    refuse(!(x1103.is_string()), at1104, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1100, at1101)?;
            }
            "effective_network" => {
                check_node_effective_network(x1100, at1101)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1100)), at1101, "not integer")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x1100)), at1101, "not integer")?;
                refuse(below(x1100, 0), at1101, "below 0")?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1100)), at1101, "not integer")?;
                refuse(below(x1100, 0), at1101, "below 0")?;
                refuse(above(x1100, 4294967294), at1101, "above 4294967294")?;
            }
            "application" => {
                check_template_start(x1100, at1101)?;
            }
            "env" => {
                refuse(!(x1100.is_object()), at1101, "not object")?;
                refuse(fields_above(x1100, 256), at1101, "more than 256 fields")?;
                for (k1105, x1106) in x1100.as_object().into_iter().flatten() {
                    let at1107 = &At::Key(at1101, k1105);
                    refuse(!(x1106.is_string()), at1107, "not string")?;
                    refuse(
                        chars_above(x1106, 32768),
                        at1107,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "vcpus_max" => {
                refuse(!(is_integer(x1100)), at1101, "not integer")?;
                refuse(below(x1100, 1), at1101, "below 1")?;
                refuse(above(x1100, 32), at1101, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x1100, at1101)?;
            }
            "mounts" => {
                refuse(!(x1100.is_array()), at1101, "not array")?;
                refuse(items_above(x1100, 64), at1101, "more than 64 items")?;
                for (i, x1108) in x1100.as_array().into_iter().flatten().enumerate() {
                    let at1109 = &At::Index(at1101, i);
                    check_node_mount_declaration(x1108, at1109)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x1100, at1101)?;
            }
            "toolkit_mounts" => {
                refuse(!(x1100.is_array()), at1101, "not array")?;
                refuse(items_above(x1100, 8), at1101, "more than 8 items")?;
                for (i, x1110) in x1100.as_array().into_iter().flatten().enumerate() {
                    let at1111 = &At::Index(at1101, i);
                    check_node_toolkit_mount(x1110, at1111)?;
                }
            }
            "export_path" => {
                refuse(!(x1100.is_string()), at1101, "not string")?;
                refuse(chars_below(x1100, 2), at1101, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1100, 4096),
                    at1101,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x1100.is_array()), at1101, "not array")?;
                refuse(items_above(x1100, 16), at1101, "more than 16 items")?;
                for (i, x1112) in x1100.as_array().into_iter().flatten().enumerate() {
                    let at1113 = &At::Index(at1101, i);
                    check_node_export(x1112, at1113)?;
                }
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1100, at1101)?;
            }
            _ => {
                return at1101.fail("unknown field");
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
    for (k1114, x1115) in v.as_object().into_iter().flatten() {
        let at1116 = &At::Key(at, k1114);
        match k1114.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x1115, at1116)?;
            }
            "container" => {
                refuse(!(x1115.is_string()), at1116, "not string")?;
                refuse(
                    chars_above(x1115, 1024),
                    at1116,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x1115.is_string()), at1116, "not string")?;
                refuse(
                    chars_above(x1115, 1048576),
                    at1116,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x1115.is_string()), at1116, "not string")?;
                refuse(
                    chars_above(x1115, 65536),
                    at1116,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x1115, at1116)?;
            }
            "error" => {
                refuse(!(x1115.is_string()), at1116, "not string")?;
                refuse(
                    chars_above(x1115, 1024),
                    at1116,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1116.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k1117, x1118) in v.as_object().into_iter().flatten() {
        let at1119 = &At::Key(at, k1117);
        match k1117.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1118, at1119)?;
            }
            "sentries" => {
                refuse(!(x1118.is_array()), at1119, "not array")?;
                refuse(items_above(x1118, 64), at1119, "more than 64 items")?;
                for (i, x1120) in x1118.as_array().into_iter().flatten().enumerate() {
                    let at1121 = &At::Index(at1119, i);
                    check_sandbox_sentry_dump(x1120, at1121)?;
                }
            }
            _ => {
                return at1119.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1122, x1123) in v.as_object().into_iter().flatten() {
        let at1124 = &At::Key(at, k1122);
        match k1122.as_str() {
            "containers" => {
                refuse(!(x1123.is_array()), at1124, "not array")?;
                refuse(items_above(x1123, 64), at1124, "more than 64 items")?;
                for (i, x1125) in x1123.as_array().into_iter().flatten().enumerate() {
                    let at1126 = &At::Index(at1124, i);
                    refuse(!(x1125.is_string()), at1126, "not string")?;
                    refuse(
                        chars_above(x1125, 1024),
                        at1126,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at1124.fail("unknown field");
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
    for (k1127, x1128) in v.as_object().into_iter().flatten() {
        let at1129 = &At::Key(at, k1127);
        match k1127.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x1128)), at1129, "not integer")?;
                refuse(below(x1128, 0), at1129, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x1128.is_boolean()), at1129, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x1128)), at1129, "not integer")?;
                refuse(below(x1128, 0), at1129, "below 0")?;
            }
            "stuck" => {
                refuse(!(x1128.is_array()), at1129, "not array")?;
                refuse(items_above(x1128, 1024), at1129, "more than 1024 items")?;
                for (i, x1130) in x1128.as_array().into_iter().flatten().enumerate() {
                    let at1131 = &At::Index(at1129, i);
                    check_sandbox_sentry_stuck(x1130, at1131)?;
                }
            }
            _ => {
                return at1129.fail("unknown field");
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
    for (k1132, x1133) in v.as_object().into_iter().flatten() {
        let at1134 = &At::Key(at, k1132);
        match k1132.as_str() {
            "name" => {
                refuse(!(x1133.is_string()), at1134, "not string")?;
                refuse(
                    chars_above(x1133, 128),
                    at1134,
                    "longer than 128 characters",
                )?;
            }
            "kind" => {
                refuse(!(x1133.is_string()), at1134, "not string")?;
                refuse(
                    !(matches!(x1133.as_str(), Some("counter" | "gauge"))),
                    at1134,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x1133.is_object()), at1134, "not object")?;
                for (k1135, x1136) in x1133.as_object().into_iter().flatten() {
                    let at1137 = &At::Key(at1134, k1135);
                    refuse(!(x1136.is_string()), at1137, "not string")?;
                    refuse(
                        chars_above(x1136, 256),
                        at1137,
                        "longer than 256 characters",
                    )?;
                }
            }
            "value" => {
                refuse(!(is_integer(x1133)), at1134, "not integer")?;
                refuse(below(x1133, 0), at1134, "below 0")?;
            }
            _ => {
                return at1134.fail("unknown field");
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
    for (k1138, x1139) in v.as_object().into_iter().flatten() {
        let at1140 = &At::Key(at, k1138);
        match k1138.as_str() {
            "execution_id" => {
                refuse(!(x1139.is_string()), at1140, "not string")?;
                refuse(!fits(&RE_5, x1139), at1140, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1139)), at1140, "not integer")?;
                refuse(below(x1139, 0), at1140, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x1139, at1140)?;
            }
            "container" => {
                refuse(!(x1139.is_string()), at1140, "not string")?;
                refuse(
                    chars_above(x1139, 1024),
                    at1140,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x1139.is_string()), at1140, "not string")?;
                refuse(
                    chars_above(x1139, 65536),
                    at1140,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x1139)), at1140, "not integer")?;
                refuse(below(x1139, 0), at1140, "below 0")?;
            }
            "metrics" => {
                refuse(!(x1139.is_array()), at1140, "not array")?;
                refuse(items_above(x1139, 4096), at1140, "more than 4096 items")?;
                for (i, x1141) in x1139.as_array().into_iter().flatten().enumerate() {
                    let at1142 = &At::Index(at1140, i);
                    check_sandbox_sentry_metric(x1141, at1142)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x1139, at1140)?;
            }
            "error" => {
                refuse(!(x1139.is_string()), at1140, "not string")?;
                refuse(
                    chars_above(x1139, 1024),
                    at1140,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1140.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k1143, x1144) in v.as_object().into_iter().flatten() {
        let at1145 = &At::Key(at, k1143);
        match k1143.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x1144)), at1145, "not integer")?;
                refuse(below(x1144, 0), at1145, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x1144)), at1145, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x1144)), at1145, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x1144)), at1145, "not integer")?;
            }
            "comm" => {
                refuse(!(x1144.is_string()), at1145, "not string")?;
                refuse(chars_above(x1144, 64), at1145, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x1144)), at1145, "not integer")?;
                refuse(below(x1144, 0), at1145, "below 0")?;
            }
            "request" => {
                refuse(!(x1144.is_string()), at1145, "not string")?;
                refuse(chars_above(x1144, 64), at1145, "longer than 64 characters")?;
            }
            _ => {
                return at1145.fail("unknown field");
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
    for (k1146, x1147) in v.as_object().into_iter().flatten() {
        let at1148 = &At::Key(at, k1146);
        match k1146.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1147, at1148)?;
            }
            "execution_id" => {
                check_execution_id(x1147, at1148)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x1147)), at1148, "not integer")?;
                refuse(below(x1147, 0), at1148, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x1147, at1148)?;
            }
            "network" => {
                check_sandbox_network_usage(x1147, at1148)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x1147, at1148)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x1147, at1148)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x1147)), at1148, "not integer")?;
                refuse(below(x1147, 0), at1148, "below 0")?;
            }
            _ => {
                return at1148.fail("unknown field");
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
    for (k1149, x1150) in v.as_object().into_iter().flatten() {
        let at1151 = &At::Key(at, k1149);
        match k1149.as_str() {
            "artifact_id" => {
                check_artifact_id(x1150, at1151)?;
            }
            "tenant_id" => {
                check_tenant_id(x1150, at1151)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1150.is_string()), at1151, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1150.is_string()), at1151, "not string")?;
                refuse(chars_below(x1150, 1), at1151, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1150, at1151)?;
            }
            "agent_wire" => {
                check_agent_wire(x1150, at1151)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1150, at1151).is_ok())
                    + usize::from(x1150.is_null());
                refuse(
                    matched != 1,
                    at1151,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1150, at1151)?;
            }
            "origin" => {
                check_node_instance_key(x1150, at1151)?;
            }
            "operation_id" => {
                check_operation_id(x1150, at1151)?;
            }
            _ => {
                return at1151.fail("unknown field");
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
    for (k1152, x1153) in v.as_object().into_iter().flatten() {
        let at1154 = &At::Key(at, k1152);
        match k1152.as_str() {
            "caller" => {
                check_node_instance_key(x1153, at1154)?;
            }
            "abandon" => {
                check_archive_abandon_request(x1153, at1154)?;
            }
            _ => {
                return at1154.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_archive_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1155, x1156) in v.as_object().into_iter().flatten() {
        let at1157 = &At::Key(at, k1155);
        match k1155.as_str() {
            "caller" => {
                check_node_instance_key(x1156, at1157)?;
            }
            "commit" => {
                check_archive_commit_request(x1156, at1157)?;
            }
            _ => {
                return at1157.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_artifact_index(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "index"), at, "missing field index")?;
    for (k1158, x1159) in v.as_object().into_iter().flatten() {
        let at1160 = &At::Key(at, k1158);
        match k1158.as_str() {
            "caller" => {
                check_node_instance_key(x1159, at1160)?;
            }
            "index" => {
                check_artifact_index_request(x1159, at1160)?;
            }
            _ => {
                return at1160.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_distributed_templates(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    for (k1161, x1162) in v.as_object().into_iter().flatten() {
        let at1163 = &At::Key(at, k1161);
        match k1161.as_str() {
            "templates" => {
                refuse(!(x1162.is_array()), at1163, "not array")?;
                refuse(items_above(x1162, 1024), at1163, "more than 1024 items")?;
                for (i, x1164) in x1162.as_array().into_iter().flatten().enumerate() {
                    let at1165 = &At::Index(at1163, i);
                    check_registered_template_ref(x1164, at1165)?;
                }
            }
            _ => {
                return at1163.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1166, x1167) in v.as_object().into_iter().flatten() {
        let at1168 = &At::Key(at, k1166);
        match k1166.as_str() {
            "caller" => {
                check_node_instance_key(x1167, at1168)?;
            }
            "request" => {
                check_handoff_commit_request(x1167, at1168)?;
            }
            _ => {
                return at1168.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1169, x1170) in v.as_object().into_iter().flatten() {
        let at1171 = &At::Key(at, k1169);
        match k1169.as_str() {
            "caller" => {
                check_node_instance_key(x1170, at1171)?;
            }
            "commit" => {
                check_replica_commit_request(x1170, at1171)?;
            }
            _ => {
                return at1171.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_release(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1172, x1173) in v.as_object().into_iter().flatten() {
        let at1174 = &At::Key(at, k1172);
        match k1172.as_str() {
            "caller" => {
                check_node_instance_key(x1173, at1174)?;
            }
            "release" => {
                check_replica_release_request(x1173, at1174)?;
            }
            _ => {
                return at1174.fail("unknown field");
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
    for (k1175, x1176) in v.as_object().into_iter().flatten() {
        let at1177 = &At::Key(at, k1175);
        match k1175.as_str() {
            "reader" => {
                check_tenant_id(x1176, at1177)?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1176, at1177).is_ok())
                    + usize::from(x1176.is_null());
                refuse(
                    matched != 1,
                    at1177,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1176.is_boolean()), at1177, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1176.is_boolean()), at1177, "not boolean")?;
            }
            _ => {
                return at1177.fail("unknown field");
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
    for (k1178, x1179) in v.as_object().into_iter().flatten() {
        let at1180 = &At::Key(at, k1178);
        match k1178.as_str() {
            "templates" => {
                refuse(!(x1179.is_array()), at1180, "not array")?;
                for (i, x1181) in x1179.as_array().into_iter().flatten().enumerate() {
                    let at1182 = &At::Index(at1180, i);
                    check_store_template_record(x1181, at1182)?;
                }
            }
            "next" => {
                let matched = usize::from(check_store_template_page_m1(x1179, at1180).is_ok())
                    + usize::from(x1179.is_null());
                refuse(
                    matched != 1,
                    at1180,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1180.fail("unknown field");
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
    for (k1183, x1184) in v.as_object().into_iter().flatten() {
        let at1185 = &At::Key(at, k1183);
        match k1183.as_str() {
            "runtime" => {
                refuse(!(x1184.is_object()), at1185, "not object")?;
            }
            "artifact_id" => {
                check_artifact_id(x1184, at1185)?;
            }
            "owner" => {
                check_tenant_id(x1184, at1185)?;
            }
            "name" => {
                refuse(!(x1184.is_string()), at1185, "not string")?;
                refuse(
                    !fits(&RE_20, x1184),
                    at1185,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "version" => {
                refuse(!(is_integer(x1184)), at1185, "not integer")?;
                refuse(below(x1184, 1), at1185, "below 1")?;
                refuse(above(x1184, 4294967295), at1185, "above 4294967295")?;
            }
            "backend" => {
                check_node_backend(x1184, at1185)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1184, at1185)?;
            }
            "origin" => {
                refuse(!(x1184.is_string()), at1185, "not string")?;
            }
            "virtual_size" => {
                refuse(!(is_integer(x1184)), at1185, "not integer")?;
                refuse(below(x1184, 0), at1185, "below 0")?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1184, at1185).is_ok())
                    + usize::from(x1184.is_null());
                refuse(
                    matched != 1,
                    at1185,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1184.is_boolean()), at1185, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1184.is_boolean()), at1185, "not boolean")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1184)), at1185, "not integer")?;
            }
            "created" => {
                refuse(!(x1184.is_boolean()), at1185, "not boolean")?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x1184, at1185).is_ok())
                    + usize::from(x1184.is_null());
                refuse(
                    matched != 1,
                    at1185,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "startups" => {
                refuse(!(x1184.is_array()), at1185, "not array")?;
                refuse(items_above(x1184, 8), at1185, "more than 8 items")?;
                for (i, x1186) in x1184.as_array().into_iter().flatten().enumerate() {
                    let at1187 = &At::Index(at1185, i);
                    check_template_startup(x1186, at1187)?;
                }
            }
            "startup_artifacts" => {
                refuse(!(x1184.is_array()), at1185, "not array")?;
                refuse(items_above(x1184, 8), at1185, "more than 8 items")?;
                for (i, x1188) in x1184.as_array().into_iter().flatten().enumerate() {
                    let at1189 = &At::Index(at1185, i);
                    check_internal_artifact_record(x1188, at1189)?;
                }
            }
            "mount_slots" => {
                refuse(!(x1184.is_array()), at1185, "not array")?;
                refuse(items_above(x1184, 16), at1185, "more than 16 items")?;
                for (i, x1190) in x1184.as_array().into_iter().flatten().enumerate() {
                    let at1191 = &At::Index(at1185, i);
                    check_template_mount_slot(x1190, at1191)?;
                }
            }
            "tools" => {
                check_template_tools(x1184, at1185)?;
            }
            _ => {
                return at1185.fail("unknown field");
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
    for (k1192, x1193) in v.as_object().into_iter().flatten() {
        let at1194 = &At::Key(at, k1192);
        match k1192.as_str() {
            "runtime" => {
                refuse(!(x1193.is_object()), at1194, "not object")?;
            }
            "artifact_id" => {
                check_artifact_id(x1193, at1194)?;
            }
            "owner" => {
                check_tenant_id(x1193, at1194)?;
            }
            "name" => {
                refuse(!(x1193.is_string()), at1194, "not string")?;
                refuse(
                    !fits(&RE_20, x1193),
                    at1194,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "created_by" => {
                refuse(!(x1193.is_string()), at1194, "not string")?;
            }
            "backend" => {
                check_node_backend(x1193, at1194)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1193, at1194)?;
            }
            "origin" => {
                refuse(!(x1193.is_string()), at1194, "not string")?;
                refuse(chars_below(x1193, 1), at1194, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1193, 128),
                    at1194,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1193.is_string()), at1194, "not string")?;
                refuse(chars_below(x1193, 1), at1194, "shorter than 1 characters")?;
            }
            "object_digests" => {
                refuse(!(x1193.is_array()), at1194, "not array")?;
                refuse(items_above(x1193, 4096), at1194, "more than 4096 items")?;
                refuse(!unique(x1193), at1194, "items repeat")?;
                for (i, x1195) in x1193.as_array().into_iter().flatten().enumerate() {
                    let at1196 = &At::Index(at1194, i);
                    check_manifest_digest(x1195, at1196)?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1193)), at1194, "not integer")?;
                refuse(below(x1193, 0), at1194, "below 0")?;
            }
            "grants" => {
                refuse(!(x1193.is_array()), at1194, "not array")?;
                refuse(items_above(x1193, 1024), at1194, "more than 1024 items")?;
                refuse(!unique(x1193), at1194, "items repeat")?;
                for (i, x1197) in x1193.as_array().into_iter().flatten().enumerate() {
                    let at1198 = &At::Index(at1194, i);
                    check_tenant_id(x1197, at1198)?;
                }
            }
            "start" => {
                check_template_start(x1193, at1194)?;
            }
            "startup" => {
                check_template_startup(x1193, at1194)?;
            }
            "mount_slots" => {
                refuse(!(x1193.is_array()), at1194, "not array")?;
                refuse(items_above(x1193, 16), at1194, "more than 16 items")?;
                for (i, x1199) in x1193.as_array().into_iter().flatten().enumerate() {
                    let at1200 = &At::Index(at1194, i);
                    check_template_mount_slot(x1199, at1200)?;
                }
            }
            "tools_release" => {
                check_tools_release_name(x1193, at1194)?;
            }
            _ => {
                return at1194.fail("unknown field");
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
    for (k1201, x1202) in v.as_object().into_iter().flatten() {
        let at1203 = &At::Key(at, k1201);
        match k1201.as_str() {
            "owner" => {
                check_tenant_id(x1202, at1203)?;
            }
            "template" => {
                check_artifact_id(x1202, at1203)?;
            }
            "startup" => {
                check_template_startup(x1202, at1203)?;
            }
            _ => {
                return at1203.fail("unknown field");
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
    for (k1204, x1205) in v.as_object().into_iter().flatten() {
        let at1206 = &At::Key(at, k1204);
        match k1204.as_str() {
            "id" => {
                check_artifact_id(x1205, at1206)?;
            }
            "tenant_id" => {
                check_tenant_id(x1205, at1206)?;
            }
            "state" => {
                check_store_toolkit_state(x1205, at1206)?;
            }
            "description" => {
                refuse(!(x1205.is_string()), at1206, "not string")?;
                refuse(
                    chars_above(x1205, 1024),
                    at1206,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1205, at1206)?;
            }
            "pushed" => {
                refuse(!(x1205.is_boolean()), at1206, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1205, at1206)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1205)), at1206, "not integer")?;
                refuse(below(x1205, 1), at1206, "below 1")?;
            }
            "error" => {
                refuse(!(x1205.is_string()), at1206, "not string")?;
                refuse(
                    chars_above(x1205, 4096),
                    at1206,
                    "longer than 4096 characters",
                )?;
            }
            "operation_id" => {
                check_operation_id(x1205, at1206)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1205)), at1206, "not integer")?;
            }
            _ => {
                return at1206.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_body(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1207, x1208) in v.as_object().into_iter().flatten() {
        let at1209 = &At::Key(at, k1207);
        match k1207.as_str() {
            "description" => {
                refuse(!(x1208.is_string()), at1209, "not string")?;
                refuse(
                    chars_above(x1208, 1024),
                    at1209,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1208, at1209)?;
            }
            "pushed" => {
                refuse(!(x1208.is_boolean()), at1209, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1208, at1209)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1208)), at1209, "not integer")?;
                refuse(below(x1208, 1), at1209, "below 1")?;
            }
            "origin" => {
                refuse(!(x1208.is_string()), at1209, "not string")?;
                refuse(chars_below(x1208, 1), at1209, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1208, 256),
                    at1209,
                    "longer than 256 characters",
                )?;
            }
            "error" => {
                refuse(!(x1208.is_string()), at1209, "not string")?;
                refuse(
                    chars_above(x1208, 4096),
                    at1209,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1209.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    refuse(missing(v, "hosts"), at, "missing field hosts")?;
    for (k1210, x1211) in v.as_object().into_iter().flatten() {
        let at1212 = &At::Key(at, k1210);
        match k1210.as_str() {
            "toolkits" => {
                refuse(!(x1211.is_array()), at1212, "not array")?;
                for (i, x1213) in x1211.as_array().into_iter().flatten().enumerate() {
                    let at1214 = &At::Index(at1212, i);
                    check_store_toolkit(x1213, at1214)?;
                }
            }
            "hosts" => {
                refuse(!(x1211.is_array()), at1212, "not array")?;
                refuse(items_above(x1211, 256), at1212, "more than 256 items")?;
                for (i, x1215) in x1211.as_array().into_iter().flatten().enumerate() {
                    let at1216 = &At::Index(at1212, i);
                    check_toolkit_host(x1215, at1216)?;
                }
            }
            _ => {
                return at1212.fail("unknown field");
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
    for (k1217, x1218) in v.as_object().into_iter().flatten() {
        let at1219 = &At::Key(at, k1217);
        match k1217.as_str() {
            "failure" => {
                let matched = usize::from(check_warm_failure(x1218, at1219).is_ok())
                    + usize::from(x1218.is_null());
                refuse(
                    matched != 1,
                    at1219,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1219.fail("unknown field");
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
    for (k1220, x1221) in v.as_object().into_iter().flatten() {
        let at1222 = &At::Key(at, k1220);
        match k1220.as_str() {
            "tenant_id" => {
                check_tenant_id(x1221, at1222)?;
            }
            "id" => {
                check_warm_profile_id(x1221, at1222)?;
            }
            "source" => {
                check_warm_source(x1221, at1222)?;
            }
            "count" => {
                refuse(!(is_integer(x1221)), at1222, "not integer")?;
                refuse(below(x1221, 1), at1222, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1221)), at1222, "not integer")?;
                refuse(below(x1221, 0), at1222, "below 0")?;
            }
            "network" => {
                check_network_input(x1221, at1222)?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x1221, at1222).is_ok())
                    + usize::from(x1221.is_null());
                refuse(
                    matched != 1,
                    at1222,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x1221)), at1222, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1221)), at1222, "not integer")?;
            }
            _ => {
                return at1222.fail("unknown field");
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
    for (k1223, x1224) in v.as_object().into_iter().flatten() {
        let at1225 = &At::Key(at, k1223);
        match k1223.as_str() {
            "source" => {
                check_warm_source(x1224, at1225)?;
            }
            "count" => {
                refuse(!(is_integer(x1224)), at1225, "not integer")?;
                refuse(below(x1224, 1), at1225, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1224)), at1225, "not integer")?;
                refuse(below(x1224, 0), at1225, "below 0")?;
            }
            "network" => {
                check_network_input(x1224, at1225)?;
            }
            "budget" => {
                refuse(
                    !(is_integer(x1224) || x1224.is_null()),
                    at1225,
                    "not integer or null",
                )?;
                refuse(below(x1224, 0), at1225, "below 0")?;
            }
            _ => {
                return at1225.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k1226, x1227) in v.as_object().into_iter().flatten() {
        let at1228 = &At::Key(at, k1226);
        match k1226.as_str() {
            "kind" => {
                refuse(!(x1227.is_string()), at1228, "not string")?;
                refuse(
                    !(matches!(x1227.as_str(), Some("tcp"))),
                    at1228,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x1227)), at1228, "not integer")?;
                refuse(below(x1227, 1), at1228, "below 1")?;
                refuse(above(x1227, 65535), at1228, "above 65535")?;
            }
            _ => {
                return at1228.fail("unknown field");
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
    for (k1229, x1230) in v.as_object().into_iter().flatten() {
        let at1231 = &At::Key(at, k1229);
        match k1229.as_str() {
            "generation" => {
                refuse(!(is_integer(x1230)), at1231, "not integer")?;
                refuse(below(x1230, 0), at1231, "below 0")?;
            }
            "entries" => {
                refuse(!(x1230.is_array()), at1231, "not array")?;
                for (i, x1232) in x1230.as_array().into_iter().flatten().enumerate() {
                    let at1233 = &At::Index(at1231, i);
                    check_template_catalog_entry(x1232, at1233)?;
                }
            }
            "complete" => {
                refuse(!(x1230.is_boolean()), at1231, "not boolean")?;
            }
            _ => {
                return at1231.fail("unknown field");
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
    for (k1234, x1235) in v.as_object().into_iter().flatten() {
        let at1236 = &At::Key(at, k1234);
        match k1234.as_str() {
            "owner" => {
                check_tenant_id(x1235, at1236)?;
            }
            "name" => {
                refuse(!(x1235.is_string()), at1236, "not string")?;
            }
            "latest" => {
                check_template_catalog_version(x1235, at1236)?;
            }
            "ready_snapshot" => {
                let matched = usize::from(check_template_catalog_version(x1235, at1236).is_ok())
                    + usize::from(x1235.is_null());
                refuse(
                    matched != 1,
                    at1236,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1236.fail("unknown field");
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
    for (k1237, x1238) in v.as_object().into_iter().flatten() {
        let at1239 = &At::Key(at, k1237);
        match k1237.as_str() {
            "generation" => {
                refuse(!(is_integer(x1238)), at1239, "not integer")?;
                refuse(below(x1238, 0), at1239, "below 0")?;
            }
            "entries" => {
                refuse(!(x1238.is_array()), at1239, "not array")?;
                for (i, x1240) in x1238.as_array().into_iter().flatten().enumerate() {
                    let at1241 = &At::Index(at1239, i);
                    check_template_catalog_entry(x1240, at1241)?;
                }
            }
            "next" => {
                let matched = usize::from(check_template_catalog_page_m1(x1238, at1239).is_ok())
                    + usize::from(x1238.is_null());
                refuse(
                    matched != 1,
                    at1239,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1239.fail("unknown field");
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
    for (k1242, x1243) in v.as_object().into_iter().flatten() {
        let at1244 = &At::Key(at, k1242);
        match k1242.as_str() {
            "record" => {
                check_store_template_record(x1243, at1244)?;
            }
            "published" => {
                refuse(!(x1243.is_boolean()), at1244, "not boolean")?;
            }
            "grants" => {
                refuse(!(x1243.is_array()), at1244, "not array")?;
                refuse(items_above(x1243, 1024), at1244, "more than 1024 items")?;
                for (i, x1245) in x1243.as_array().into_iter().flatten().enumerate() {
                    let at1246 = &At::Index(at1244, i);
                    check_tenant_id(x1245, at1246)?;
                }
            }
            "ready" => {
                refuse(!(x1243.is_boolean()), at1244, "not boolean")?;
            }
            _ => {
                return at1244.fail("unknown field");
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
    for (k1247, x1248) in v.as_object().into_iter().flatten() {
        let at1249 = &At::Key(at, k1247);
        match k1247.as_str() {
            "action" => {
                check_template_hook_action(x1248, at1249)?;
            }
            "mode" => {
                check_template_hook_mode(x1248, at1249)?;
            }
            "on_failure" => {
                check_template_hook_failure(x1248, at1249)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1248)), at1249, "not integer")?;
                refuse(below(x1248, 100), at1249, "below 100")?;
                refuse(above(x1248, 600000), at1249, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x1248, at1249)?;
            }
            _ => {
                return at1249.fail("unknown field");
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
    for (k1250, x1251) in v.as_object().into_iter().flatten() {
        let at1252 = &At::Key(at, k1250);
        match k1250.as_str() {
            "before_checkpoint" => {
                check_template_hook(x1251, at1252)?;
            }
            "after_restore" => {
                check_template_hook(x1251, at1252)?;
            }
            _ => {
                return at1252.fail("unknown field");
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
    for (k1253, x1254) in v.as_object().into_iter().flatten() {
        let at1255 = &At::Key(at, k1253);
        match k1253.as_str() {
            "probe" => {
                check_template_liveness_probe(x1254, at1255)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1254)), at1255, "not integer")?;
                refuse(below(x1254, 1000), at1255, "below 1000")?;
                refuse(above(x1254, 600000), at1255, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1254)), at1255, "not integer")?;
                refuse(below(x1254, 100), at1255, "below 100")?;
                refuse(above(x1254, 60000), at1255, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x1254)), at1255, "not integer")?;
                refuse(below(x1254, 1), at1255, "below 1")?;
                refuse(above(x1254, 100), at1255, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x1254)), at1255, "not integer")?;
                refuse(below(x1254, 0), at1255, "below 0")?;
                refuse(above(x1254, 3600000), at1255, "above 3600000")?;
            }
            _ => {
                return at1255.fail("unknown field");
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
    for (k1256, x1257) in v.as_object().into_iter().flatten() {
        let at1258 = &At::Key(at, k1256);
        match k1256.as_str() {
            "name" => {
                refuse(!(x1257.is_string()), at1258, "not string")?;
                refuse(chars_above(x1257, 32), at1258, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_11, x1257),
                    at1258,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x1257.is_string()), at1258, "not string")?;
                refuse(chars_below(x1257, 2), at1258, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1257, 4096),
                    at1258,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x1257.is_string()), at1258, "not string")?;
                refuse(chars_above(x1257, 64), at1258, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_12, x1257),
                    at1258,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x1257.is_string()), at1258, "not string")?;
                refuse(chars_below(x1257, 1), at1258, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1257, 256),
                    at1258,
                    "longer than 256 characters",
                )?;
            }
            "access" => {
                check_sandbox_mount_access(x1257, at1258)?;
            }
            "required" => {
                refuse(!(x1257.is_boolean()), at1258, "not boolean")?;
            }
            _ => {
                return at1258.fail("unknown field");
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
    for (k1259, x1260) in v.as_object().into_iter().flatten() {
        let at1261 = &At::Key(at, k1259);
        match k1259.as_str() {
            "request" => {
                check_node_template_publish_request(x1260, at1261)?;
            }
            "backend" => {
                check_node_backend(x1260, at1261)?;
            }
            "name" => {
                refuse(!(x1260.is_string()), at1261, "not string")?;
                refuse(
                    !fits(&RE_20, x1260),
                    at1261,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x1260, at1261)?;
            }
            "grants" => {
                refuse(!(x1260.is_array()), at1261, "not array")?;
                refuse(items_above(x1260, 1024), at1261, "more than 1024 items")?;
                refuse(!unique(x1260), at1261, "items repeat")?;
                for (i, x1262) in x1260.as_array().into_iter().flatten().enumerate() {
                    let at1263 = &At::Index(at1261, i);
                    check_tenant_id(x1262, at1263)?;
                }
            }
            "start" => {
                check_template_start(x1260, at1261)?;
            }
            "startup" => {
                check_published_startup_plan(x1260, at1261)?;
            }
            _ => {
                return at1261.fail("unknown field");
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
    for (k1264, x1265) in v.as_object().into_iter().flatten() {
        let at1266 = &At::Key(at, k1264);
        match k1264.as_str() {
            "probe" => {
                check_readiness_probe(x1265, at1266)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1265)), at1266, "not integer")?;
                refuse(below(x1265, 100), at1266, "below 100")?;
                refuse(above(x1265, 60000), at1266, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x1265)), at1266, "not integer")?;
                refuse(below(x1265, 1), at1266, "below 1")?;
                refuse(above(x1265, 1800), at1266, "above 1800")?;
            }
            _ => {
                return at1266.fail("unknown field");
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
    for (k1267, x1268) in v.as_object().into_iter().flatten() {
        let at1269 = &At::Key(at, k1267);
        match k1267.as_str() {
            "cpu_mitigations" => {
                refuse(!(x1268.is_boolean()), at1269, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x1268.is_boolean()), at1269, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x1268.is_boolean()), at1269, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x1268.is_boolean()), at1269, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x1268.is_boolean()), at1269, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x1268.is_boolean()), at1269, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x1268.is_boolean()), at1269, "not boolean")?;
            }
            _ => {
                return at1269.fail("unknown field");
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
    for (k1270, x1271) in v.as_object().into_iter().flatten() {
        let at1272 = &At::Key(at, k1270);
        match k1270.as_str() {
            "stop" => {
                check_application_stop(x1271, at1272)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1271)), at1272, "not integer")?;
                refuse(below(x1271, 0), at1272, "below 0")?;
                refuse(above(x1271, 4294967294), at1272, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x1271.is_array()), at1272, "not array")?;
                refuse(items_below(x1271, 1), at1272, "fewer than 1 items")?;
                refuse(items_above(x1271, 256), at1272, "more than 256 items")?;
                for (i, x1273) in x1271.as_array().into_iter().flatten().enumerate() {
                    let at1274 = &At::Index(at1272, i);
                    refuse(!(x1273.is_string()), at1274, "not string")?;
                    refuse(chars_below(x1273, 1), at1274, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x1273, 4096),
                        at1274,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x1271.is_object()), at1272, "not object")?;
                refuse(fields_above(x1271, 128), at1272, "more than 128 fields")?;
                for (k1275, x1276) in x1271.as_object().into_iter().flatten() {
                    let at1277 = &At::Key(at1272, k1275);
                    refuse(!(x1276.is_string()), at1277, "not string")?;
                    refuse(
                        chars_above(x1276, 32768),
                        at1277,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x1271, at1272).is_ok())
                    + usize::from(x1271.is_null());
                refuse(
                    matched != 1,
                    at1272,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x1271, at1272).is_ok())
                    + usize::from(x1271.is_null());
                refuse(
                    matched != 1,
                    at1272,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x1271, at1272)?;
            }
            "liveness" => {
                check_template_liveness(x1271, at1272)?;
            }
            "restart" => {
                check_template_restart(x1271, at1272)?;
            }
            "envd" => {
                refuse(!(x1271.is_boolean()), at1272, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x1271.is_boolean()), at1272, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x1271, at1272)?;
            }
            "disk_atime" => {
                check_disk_atime(x1271, at1272)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1271)), at1272, "not integer")?;
                refuse(below(x1271, 1), at1272, "below 1")?;
                refuse(above(x1271, 1048576), at1272, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x1271, at1272)?;
            }
            _ => {
                return at1272.fail("unknown field");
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
    for (k1278, x1279) in v.as_object().into_iter().flatten() {
        let at1280 = &At::Key(at, k1278);
        match k1278.as_str() {
            "artifact_id" => {
                check_artifact_id(x1279, at1280)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1279)), at1280, "not integer")?;
                refuse(below(x1279, 1), at1280, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1279)), at1280, "not integer")?;
                refuse(below(x1279, 128), at1280, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1279, at1280)?;
            }
            "class" => {
                check_node_class(x1279, at1280)?;
            }
            "tools_drive_digest" => {
                refuse(!(x1279.is_string()), at1280, "not string")?;
                refuse(
                    !fits(&RE_3, x1279),
                    at1280,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "built_at" => {
                refuse(!(is_integer(x1279)), at1280, "not integer")?;
            }
            "producer" => {
                check_template_startup_producer(x1279, at1280)?;
            }
            _ => {
                return at1280.fail("unknown field");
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
    for (k1281, x1282) in v.as_object().into_iter().flatten() {
        let at1283 = &At::Key(at, k1281);
        match k1281.as_str() {
            "accepted_fence" => {
                refuse(!(is_integer(x1282)), at1283, "not integer")?;
                refuse(below(x1282, 1), at1283, "below 1")?;
            }
            "accepted_revision" => {
                refuse(!(is_integer(x1282)), at1283, "not integer")?;
                refuse(below(x1282, 1), at1283, "below 1")?;
            }
            "refused" => {
                refuse(!(x1282.is_array()), at1283, "not array")?;
                refuse(items_above(x1282, 1024), at1283, "more than 1024 items")?;
                for (i, x1284) in x1282.as_array().into_iter().flatten().enumerate() {
                    let at1285 = &At::Index(at1283, i);
                    check_template_target_refusal(x1284, at1285)?;
                }
            }
            _ => {
                return at1283.fail("unknown field");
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
    for (k1286, x1287) in v.as_object().into_iter().flatten() {
        let at1288 = &At::Key(at, k1286);
        match k1286.as_str() {
            "fence" => {
                refuse(!(is_integer(x1287)), at1288, "not integer")?;
                refuse(below(x1287, 1), at1288, "below 1")?;
            }
            "revision" => {
                refuse(!(is_integer(x1287)), at1288, "not integer")?;
                refuse(below(x1287, 1), at1288, "below 1")?;
            }
            "templates" => {
                refuse(!(x1287.is_array()), at1288, "not array")?;
                refuse(items_above(x1287, 1024), at1288, "more than 1024 items")?;
                for (i, x1289) in x1287.as_array().into_iter().flatten().enumerate() {
                    let at1290 = &At::Index(at1288, i);
                    check_registered_template_ref(x1289, at1290)?;
                }
            }
            "toolkits" => {
                refuse(!(x1287.is_array()), at1288, "not array")?;
                refuse(items_above(x1287, 8192), at1288, "more than 8192 items")?;
                for (i, x1291) in x1287.as_array().into_iter().flatten().enumerate() {
                    let at1292 = &At::Index(at1288, i);
                    check_pushed_toolkit(x1291, at1292)?;
                }
            }
            "tools" => {
                refuse(!(x1287.is_array()), at1288, "not array")?;
                refuse(items_above(x1287, 256), at1288, "more than 256 items")?;
                for (i, x1293) in x1287.as_array().into_iter().flatten().enumerate() {
                    let at1294 = &At::Index(at1288, i);
                    check_tools_image(x1293, at1294)?;
                }
            }
            "kernels" => {
                refuse(!(x1287.is_array()), at1288, "not array")?;
                refuse(items_above(x1287, 256), at1288, "more than 256 items")?;
                for (i, x1295) in x1287.as_array().into_iter().flatten().enumerate() {
                    let at1296 = &At::Index(at1288, i);
                    check_tools_kernel(x1295, at1296)?;
                }
            }
            _ => {
                return at1288.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_target_refusal(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k1297, x1298) in v.as_object().into_iter().flatten() {
        let at1299 = &At::Key(at, k1297);
        match k1297.as_str() {
            "artifact_id" => {
                check_artifact_id(x1298, at1299)?;
            }
            "reason" => {
                refuse(!(x1298.is_string()), at1299, "not string")?;
                refuse(
                    !(matches!(
                        x1298.as_str(),
                        Some(
                            "origin_not_read"
                                | "backend_not_linked"
                                | "duplicate"
                                | "disks_not_served"
                        )
                    )),
                    at1299,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1299.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_tools(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    refuse(missing(v, "image"), at, "missing field image")?;
    for (k1300, x1301) in v.as_object().into_iter().flatten() {
        let at1302 = &At::Key(at, k1300);
        match k1300.as_str() {
            "release" => {
                check_tools_release_name(x1301, at1302)?;
            }
            "image" => {
                check_tools_image(x1301, at1302)?;
            }
            "kernel" => {
                check_tools_kernel(x1301, at1302)?;
            }
            _ => {
                return at1302.fail("unknown field");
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
    for (k1303, x1304) in v.as_object().into_iter().flatten() {
        let at1305 = &At::Key(at, k1303);
        match k1303.as_str() {
            "tenant_id" => {
                check_tenant_id(x1304, at1305)?;
            }
            "archived" => {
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
    for (k1306, x1307) in v.as_object().into_iter().flatten() {
        let at1308 = &At::Key(at, k1306);
        match k1306.as_str() {
            "tenant_id" => {
                check_tenant_id(x1307, at1308)?;
            }
            "auth_epoch" => {
                refuse(!(is_integer(x1307)), at1308, "not integer")?;
                refuse(below(x1307, 0), at1308, "below 0")?;
            }
            "network_ceiling" => {
                check_network_policy_reference(x1307, at1308)?;
            }
            "revoked" => {
                refuse(!(x1307.is_boolean()), at1308, "not boolean")?;
            }
            "quota_mode" => {
                check_quota_mode(x1307, at1308)?;
            }
            "quota_limit" => {
                refuse(!(is_integer(x1307)), at1308, "not integer")?;
                refuse(below(x1307, 0), at1308, "below 0")?;
            }
            "quota_margin" => {
                refuse(!(is_integer(x1307)), at1308, "not integer")?;
                refuse(below(x1307, 0), at1308, "below 0")?;
            }
            "redis_degrade" => {
                check_redis_degrade_mode(x1307, at1308)?;
            }
            "local_bucket_capacity" => {
                refuse(!(is_integer(x1307)), at1308, "not integer")?;
                refuse(below(x1307, 0), at1308, "below 0")?;
            }
            "local_refill_per_second" => {
                refuse(!(x1307.is_number()), at1308, "not number")?;
                refuse(below(x1307, 0), at1308, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x1307, at1308)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x1307)), at1308, "not integer")?;
                refuse(below(x1307, 0), at1308, "below 0")?;
            }
            "artifact_sharing" => {
                check_artifact_sharing(x1307, at1308)?;
            }
            "fork_max" => {
                refuse(!(is_integer(x1307)), at1308, "not integer")?;
                refuse(below(x1307, 1), at1308, "below 1")?;
            }
            "sandbox_vcpus_max" => {
                refuse(!(is_integer(x1307)), at1308, "not integer")?;
                refuse(below(x1307, 1), at1308, "below 1")?;
            }
            "sandbox_mem_mib_max" => {
                refuse(!(is_integer(x1307)), at1308, "not integer")?;
                refuse(below(x1307, 1), at1308, "below 1")?;
            }
            "default_class" => {
                check_sandbox_class(x1307, at1308)?;
            }
            "max_class" => {
                check_sandbox_class(x1307, at1308)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x1307, at1308)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x1307, at1308)?;
            }
            "virt" => {
                check_tenant_virt(x1307, at1308)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1307, at1308)?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1307)), at1308, "not integer")?;
            }
            _ => {
                return at1308.fail("unknown field");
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
    for (k1309, x1310) in v.as_object().into_iter().flatten() {
        let at1311 = &At::Key(at, k1309);
        match k1309.as_str() {
            "revision" => {
                refuse(!(is_integer(x1310)), at1311, "not integer")?;
                refuse(below(x1310, 0), at1311, "below 0")?;
            }
            "template_generation" => {
                refuse(!(is_integer(x1310)), at1311, "not integer")?;
                refuse(below(x1310, 0), at1311, "below 0")?;
            }
            "policies" => {
                refuse(!(x1310.is_array()), at1311, "not array")?;
                for (i, x1312) in x1310.as_array().into_iter().flatten().enumerate() {
                    let at1313 = &At::Index(at1311, i);
                    check_tenant_policy(x1312, at1313)?;
                }
            }
            "warm_profiles" => {
                refuse(!(x1310.is_array()), at1311, "not array")?;
                for (i, x1314) in x1310.as_array().into_iter().flatten().enumerate() {
                    let at1315 = &At::Index(at1311, i);
                    check_store_warm_profile(x1314, at1315)?;
                }
            }
            "warm_templates" => {
                refuse(!(x1310.is_array()), at1311, "not array")?;
                for (i, x1316) in x1310.as_array().into_iter().flatten().enumerate() {
                    let at1317 = &At::Index(at1311, i);
                    check_warm_template_view(x1316, at1317)?;
                }
            }
            _ => {
                return at1311.fail("unknown field");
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
    for (k1318, x1319) in v.as_object().into_iter().flatten() {
        let at1320 = &At::Key(at, k1318);
        match k1318.as_str() {
            "tenant_id" => {
                check_tenant_id(x1319, at1320)?;
            }
            "name" => {
                check_tenant_name(x1319, at1320)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1319)), at1320, "not integer")?;
            }
            _ => {
                return at1320.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_registration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k1321, x1322) in v.as_object().into_iter().flatten() {
        let at1323 = &At::Key(at, k1321);
        match k1321.as_str() {
            "name" => {
                check_tenant_name(x1322, at1323)?;
            }
            _ => {
                return at1323.fail("unknown field");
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
    for (k1324, x1325) in v.as_object().into_iter().flatten() {
        let at1326 = &At::Key(at, k1324);
        match k1324.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x1325) || x1325.is_null()),
                    at1326,
                    "not integer or null",
                )?;
                refuse(below(x1325, 1), at1326, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x1325) || x1325.is_null()),
                    at1326,
                    "not integer or null",
                )?;
                refuse(below(x1325, 1), at1326, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x1325)), at1326, "not integer")?;
                refuse(below(x1325, 1), at1326, "below 1")?;
                refuse(above(x1325, 3600), at1326, "above 3600")?;
            }
            _ => {
                return at1326.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_fail_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k1327, x1328) in v.as_object().into_iter().flatten() {
        let at1329 = &At::Key(at, k1327);
        match k1327.as_str() {
            "operation_id" => {
                check_operation_id(x1328, at1329)?;
            }
            "error" => {
                refuse(!(x1328.is_string()), at1329, "not string")?;
                refuse(
                    chars_above(x1328, 4096),
                    at1329,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1329.fail("unknown field");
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
    for (k1330, x1331) in v.as_object().into_iter().flatten() {
        let at1332 = &At::Key(at, k1330);
        match k1330.as_str() {
            "hosts" => {
                refuse(!(x1331.is_array()), at1332, "not array")?;
                refuse(items_above(x1331, 256), at1332, "more than 256 items")?;
                refuse(!unique(x1331), at1332, "items repeat")?;
                for (i, x1333) in x1331.as_array().into_iter().flatten().enumerate() {
                    let at1334 = &At::Index(at1332, i);
                    check_toolkit_host(x1333, at1334)?;
                }
            }
            _ => {
                return at1332.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_push_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1335, x1336) in v.as_object().into_iter().flatten() {
        let at1337 = &At::Key(at, k1335);
        match k1335.as_str() {
            "tenant_id" => {
                check_tenant_id(x1336, at1337)?;
            }
            "pushed" => {
                refuse(!(x1336.is_boolean()), at1337, "not boolean")?;
            }
            _ => {
                return at1337.fail("unknown field");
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
    for (k1338, x1339) in v.as_object().into_iter().flatten() {
        let at1340 = &At::Key(at, k1338);
        match k1338.as_str() {
            "operation_id" => {
                check_operation_id(x1339, at1340)?;
            }
            "digest" => {
                check_node_image_digest(x1339, at1340)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1339)), at1340, "not integer")?;
                refuse(below(x1339, 1), at1340, "below 1")?;
            }
            "origin" => {
                refuse(!(x1339.is_string()), at1340, "not string")?;
                refuse(chars_below(x1339, 1), at1340, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1339, 256),
                    at1340,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1340.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1341, x1342) in v.as_object().into_iter().flatten() {
        let at1343 = &At::Key(at, k1341);
        match k1341.as_str() {
            "description" => {
                refuse(!(x1342.is_string()), at1343, "not string")?;
                refuse(
                    chars_above(x1342, 1024),
                    at1343,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1342, at1343)?;
            }
            "pushed" => {
                refuse(!(x1342.is_boolean()), at1343, "not boolean")?;
            }
            _ => {
                return at1343.fail("unknown field");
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
    for (k1344, x1345) in v.as_object().into_iter().flatten() {
        let at1346 = &At::Key(at, k1344);
        match k1344.as_str() {
            "system" => {
                refuse(!(x1345.is_string()), at1346, "not string")?;
                refuse(
                    !(matches!(x1345.as_str(), Some("linux" | "windows" | "macos"))),
                    at1346,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1345.is_string()), at1346, "not string")?;
                refuse(
                    !(matches!(x1345.as_str(), Some("x86_64" | "aarch64"))),
                    at1346,
                    "not a value of the enumeration",
                )?;
            }
            "flavor" => {
                refuse(!(x1345.is_string()), at1346, "not string")?;
                refuse(
                    !(matches!(x1345.as_str(), Some("plain" | "envd" | "agent"))),
                    at1346,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1345, at1346)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1345)), at1346, "not integer")?;
                refuse(below(x1345, 1), at1346, "below 1")?;
            }
            "format" => {
                refuse(!(x1345.is_string()), at1346, "not string")?;
                refuse(
                    !(matches!(x1345.as_str(), Some("tools-erofs" | "agent-disk-fat32"))),
                    at1346,
                    "not a value of the enumeration",
                )?;
            }
            "tools_version" => {
                refuse(!(x1345.is_string()), at1346, "not string")?;
                refuse(
                    !fits(&RE_4, x1345),
                    at1346,
                    "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
                )?;
            }
            "agent_wire" => {
                check_agent_wire(x1345, at1346)?;
            }
            "envd_version" => {
                check_envd_version(x1345, at1346)?;
            }
            "sentry_revision" => {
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

fn check_tools_kernel(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1347, x1348) in v.as_object().into_iter().flatten() {
        let at1349 = &At::Key(at, k1347);
        match k1347.as_str() {
            "architecture" => {
                refuse(!(x1348.is_string()), at1349, "not string")?;
                refuse(
                    !(matches!(x1348.as_str(), Some("x86_64" | "aarch64"))),
                    at1349,
                    "not a value of the enumeration",
                )?;
            }
            "backend" => {
                refuse(!(x1348.is_string()), at1349, "not string")?;
                refuse(
                    !(matches!(x1348.as_str(), Some("firecracker" | "cloud-hv"))),
                    at1349,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1348, at1349)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 1), at1349, "below 1")?;
            }
            "release" => {
                refuse(!(x1348.is_string()), at1349, "not string")?;
                refuse(chars_below(x1348, 1), at1349, "shorter than 1 characters")?;
                refuse(chars_above(x1348, 64), at1349, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_23, x1348),
                    at1349,
                    "does not match ^[0-9A-Za-z._+-]+$",
                )?;
            }
            "switcher_revision" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 1), at1349, "below 1")?;
            }
            _ => {
                return at1349.fail("unknown field");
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
    for (k1350, x1351) in v.as_object().into_iter().flatten() {
        let at1352 = &At::Key(at, k1350);
        match k1350.as_str() {
            "name" => {
                check_tools_release_name(x1351, at1352)?;
            }
            "state" => {
                check_tools_release_state(x1351, at1352)?;
            }
            "images" => {
                refuse(!(x1351.is_array()), at1352, "not array")?;
                refuse(items_below(x1351, 1), at1352, "fewer than 1 items")?;
                refuse(items_above(x1351, 16), at1352, "more than 16 items")?;
                for (i, x1353) in x1351.as_array().into_iter().flatten().enumerate() {
                    let at1354 = &At::Index(at1352, i);
                    check_tools_image(x1353, at1354)?;
                }
            }
            "kernels" => {
                refuse(!(x1351.is_array()), at1352, "not array")?;
                refuse(items_above(x1351, 8), at1352, "more than 8 items")?;
                for (i, x1355) in x1351.as_array().into_iter().flatten().enumerate() {
                    let at1356 = &At::Index(at1352, i);
                    check_tools_kernel(x1355, at1356)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x1351)), at1352, "not integer")?;
            }
            "activated" => {
                refuse(!(is_integer(x1351)), at1352, "not integer")?;
                refuse(below(x1351, 1), at1352, "below 1")?;
            }
            _ => {
                return at1352.fail("unknown field");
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
    for (k1357, x1358) in v.as_object().into_iter().flatten() {
        let at1359 = &At::Key(at, k1357);
        match k1357.as_str() {
            "images" => {
                refuse(!(x1358.is_array()), at1359, "not array")?;
                refuse(items_below(x1358, 1), at1359, "fewer than 1 items")?;
                refuse(items_above(x1358, 16), at1359, "more than 16 items")?;
                for (i, x1360) in x1358.as_array().into_iter().flatten().enumerate() {
                    let at1361 = &At::Index(at1359, i);
                    check_tools_image(x1360, at1361)?;
                }
            }
            "kernels" => {
                refuse(!(x1358.is_array()), at1359, "not array")?;
                refuse(items_above(x1358, 8), at1359, "more than 8 items")?;
                for (i, x1362) in x1358.as_array().into_iter().flatten().enumerate() {
                    let at1363 = &At::Index(at1359, i);
                    check_tools_kernel(x1362, at1363)?;
                }
            }
            _ => {
                return at1359.fail("unknown field");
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
    for (k1364, x1365) in v.as_object().into_iter().flatten() {
        let at1366 = &At::Key(at, k1364);
        match k1364.as_str() {
            "releases" => {
                refuse(!(x1365.is_array()), at1366, "not array")?;
                refuse(items_above(x1365, 4096), at1366, "more than 4096 items")?;
                for (i, x1367) in x1365.as_array().into_iter().flatten().enumerate() {
                    let at1368 = &At::Index(at1366, i);
                    check_tools_release(x1367, at1368)?;
                }
            }
            _ => {
                return at1366.fail("unknown field");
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
    for (k1369, x1370) in v.as_object().into_iter().flatten() {
        let at1371 = &At::Key(at, k1369);
        match k1369.as_str() {
            "operation_id" => {
                refuse(!(x1370.is_string()), at1371, "not string")?;
                refuse(!fits(&RE_5, x1370), at1371, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1370.is_string()), at1371, "not string")?;
                refuse(!fits(&RE_5, x1370), at1371, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1370)), at1371, "not integer")?;
                refuse(below(x1370, 0), at1371, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x1370, at1371)?;
            }
            "env" => {
                refuse(!(x1370.is_object()), at1371, "not object")?;
                refuse(fields_above(x1370, 128), at1371, "more than 128 fields")?;
                for (k1372, x1373) in x1370.as_object().into_iter().flatten() {
                    let at1374 = &At::Key(at1371, k1372);
                    refuse(!(x1373.is_string()), at1374, "not string")?;
                    refuse(
                        chars_above(x1373, 32768),
                        at1374,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "remove" => {
                refuse(!(x1370.is_array()), at1371, "not array")?;
                refuse(items_above(x1370, 128), at1371, "more than 128 items")?;
                refuse(!unique(x1370), at1371, "items repeat")?;
                for (i, x1375) in x1370.as_array().into_iter().flatten().enumerate() {
                    let at1376 = &At::Index(at1371, i);
                    refuse(!(x1375.is_string()), at1376, "not string")?;
                    refuse(
                        chars_above(x1375, 256),
                        at1376,
                        "longer than 256 characters",
                    )?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x1370)), at1371, "not integer")?;
                refuse(below(x1370, 0), at1371, "below 0")?;
                refuse(above(x1370, 4294967294), at1371, "above 4294967294")?;
            }
            _ => {
                return at1371.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k1377, x1378) in v.as_object().into_iter().flatten() {
        let at1379 = &At::Key(at, k1377);
        match k1377.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x1378)), at1379, "not integer")?;
                refuse(below(x1378, 1), at1379, "below 1")?;
                refuse(above(x1378, 32), at1379, "above 32")?;
            }
            _ => {
                return at1379.fail("unknown field");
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
    for (k1380, x1381) in v.as_object().into_iter().flatten() {
        let at1382 = &At::Key(at, k1380);
        match k1380.as_str() {
            "tenant_id" => {
                check_tenant_id(x1381, at1382)?;
            }
            "operation_id" => {
                check_operation_id(x1381, at1382)?;
            }
            "source" => {
                check_warm_source(x1381, at1382)?;
            }
            "key" => {
                check_warm_key(x1381, at1382)?;
            }
            _ => {
                return at1382.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_created(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k1383, x1384) in v.as_object().into_iter().flatten() {
        let at1385 = &At::Key(at, k1383);
        match k1383.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1384, at1385)?;
            }
            _ => {
                return at1385.fail("unknown field");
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
    for (k1386, x1387) in v.as_object().into_iter().flatten() {
        let at1388 = &At::Key(at, k1386);
        match k1386.as_str() {
            "reason" => {
                refuse(!(x1387.is_string()), at1388, "not string")?;
                refuse(
                    !(matches!(
                        x1387.as_str(),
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
                    at1388,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x1387.is_string()), at1388, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x1387)), at1388, "not integer")?;
            }
            _ => {
                return at1388.fail("unknown field");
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
    for (k1389, x1390) in v.as_object().into_iter().flatten() {
        let at1391 = &At::Key(at, k1389);
        match k1389.as_str() {
            "state" => {
                check_warm_resolution_state(x1390, at1391)?;
            }
            "key" => {
                let matched = usize::from(check_warm_key(x1390, at1391).is_ok())
                    + usize::from(x1390.is_null());
                refuse(
                    matched != 1,
                    at1391,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x1390.is_string()), at1391, "not string")?;
            }
            _ => {
                return at1391.fail("unknown field");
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
    for (k1392, x1393) in v.as_object().into_iter().flatten() {
        let at1394 = &At::Key(at, k1392);
        match k1392.as_str() {
            "tenant_id" => {
                check_tenant_id(x1393, at1394)?;
            }
            "source" => {
                check_warm_source(x1393, at1394)?;
            }
            _ => {
                return at1394.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k1395, x1396) in v.as_object().into_iter().flatten() {
        let at1397 = &At::Key(at, k1395);
        match k1395.as_str() {
            "kind" => {
                refuse(!(x1396.is_string()), at1397, "not string")?;
                refuse(
                    !(matches!(x1396.as_str(), Some("restore"))),
                    at1397,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x1396.is_string()), at1397, "not string")?;
                refuse(chars_below(x1396, 1), at1397, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1396, 256),
                    at1397,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1397.fail("unknown field");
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
    for (k1398, x1399) in v.as_object().into_iter().flatten() {
        let at1400 = &At::Key(at, k1398);
        match k1398.as_str() {
            "tenant_id" => {
                check_tenant_id(x1399, at1400)?;
            }
            "sandbox_ids" => {
                refuse(!(x1399.is_array()), at1400, "not array")?;
                refuse(items_below(x1399, 1), at1400, "fewer than 1 items")?;
                refuse(items_above(x1399, 64), at1400, "more than 64 items")?;
                refuse(!unique(x1399), at1400, "items repeat")?;
                for (i, x1401) in x1399.as_array().into_iter().flatten().enumerate() {
                    let at1402 = &At::Index(at1400, i);
                    check_sandbox_id(x1401, at1402)?;
                }
            }
            _ => {
                return at1400.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_kill_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1403, x1404) in v.as_object().into_iter().flatten() {
        let at1405 = &At::Key(at, k1403);
        match k1403.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1404, at1405)?;
            }
            "outcome" => {
                check_warm_stock_kill_outcome(x1404, at1405)?;
            }
            _ => {
                return at1405.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_killed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "results"), at, "missing field results")?;
    for (k1406, x1407) in v.as_object().into_iter().flatten() {
        let at1408 = &At::Key(at, k1406);
        match k1406.as_str() {
            "results" => {
                refuse(!(x1407.is_array()), at1408, "not array")?;
                for (i, x1409) in x1407.as_array().into_iter().flatten().enumerate() {
                    let at1410 = &At::Index(at1408, i);
                    check_warm_stock_kill_result(x1409, at1410)?;
                }
            }
            _ => {
                return at1408.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1411, x1412) in v.as_object().into_iter().flatten() {
        let at1413 = &At::Key(at, k1411);
        match k1411.as_str() {
            "sandboxes" => {
                refuse(!(x1412.is_array()), at1413, "not array")?;
                refuse(items_above(x1412, 1024), at1413, "more than 1024 items")?;
                for (i, x1414) in x1412.as_array().into_iter().flatten().enumerate() {
                    let at1415 = &At::Index(at1413, i);
                    check_warm_stock_listed(x1414, at1415)?;
                }
            }
            "truncated" => {
                refuse(!(x1412.is_boolean()), at1413, "not boolean")?;
            }
            _ => {
                return at1413.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1416, x1417) in v.as_object().into_iter().flatten() {
        let at1418 = &At::Key(at, k1416);
        match k1416.as_str() {
            "tenant_id" => {
                check_tenant_id(x1417, at1418)?;
            }
            "key" => {
                check_warm_key(x1417, at1418)?;
            }
            _ => {
                return at1418.fail("unknown field");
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
    for (k1419, x1420) in v.as_object().into_iter().flatten() {
        let at1421 = &At::Key(at, k1419);
        match k1419.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1420, at1421)?;
            }
            "node" => {
                check_node_id(x1420, at1421)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x1420)), at1421, "not integer")?;
                refuse(below(x1420, 0), at1421, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x1420.is_boolean()), at1421, "not boolean")?;
            }
            _ => {
                return at1421.fail("unknown field");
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
    for (k1422, x1423) in v.as_object().into_iter().flatten() {
        let at1424 = &At::Key(at, k1422);
        match k1422.as_str() {
            "tenant_id" => {
                check_tenant_id(x1423, at1424)?;
            }
            "template" => {
                refuse(!(x1423.is_string()), at1424, "not string")?;
                refuse(chars_below(x1423, 1), at1424, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1423, 256),
                    at1424,
                    "longer than 256 characters",
                )?;
            }
            "kind" => {
                check_warm_template_kind(x1423, at1424)?;
            }
            "record" => {
                let matched = usize::from(check_store_template_record(x1423, at1424).is_ok())
                    + usize::from(x1423.is_null());
                refuse(
                    matched != 1,
                    at1424,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1424.fail("unknown field");
            }
        }
    }
    Ok(())
}

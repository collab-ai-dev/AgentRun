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
        "EndedRunAnswer" => check_ended_run_answer,
        "EndedRunOutcome" => check_ended_run_outcome,
        "EndedRunReport" => check_ended_run_report,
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
        "FeedEpoch" => check_feed_epoch,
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
        "KeptCopyAnswer" => check_kept_copy_answer,
        "KeptCopyQuery" => check_kept_copy_query,
        "LifecyclePolicy" => check_lifecycle_policy,
        "LostArtifact" => check_lost_artifact,
        "LostArtifactPage" => check_lost_artifact_page,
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
        "NodeContact" => check_node_contact,
        "NodeContactQuery" => check_node_contact_query,
        "NodeContactState" => check_node_contact_state,
        "NodeContactStates" => check_node_contact_states,
        "NodeContacts" => check_node_contacts,
        "NodeContactsRecorded" => check_node_contacts_recorded,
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
        "NodeHeard" => check_node_heard,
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
        "NodeRetirement" => check_node_retirement,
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
        "NodesHeard" => check_nodes_heard,
        "ObjectCompression" => check_object_compression,
        "ObjectCopyRef" => check_object_copy_ref,
        "ObjectReachAnswer" => check_object_reach_answer,
        "ObjectReachQuery" => check_object_reach_query,
        "OperationChanges" => check_operation_changes,
        "OperationChildState" => check_operation_child_state,
        "OperationCreateRequest" => check_operation_create_request,
        "OperationEvent" => check_operation_event,
        "OperationEventBatch" => check_operation_event_batch,
        "OperationFailureRequest" => check_operation_failure_request,
        "OperationId" => check_operation_id,
        "OperationKind" => check_operation_kind,
        "OperationKnown" => check_operation_known,
        "OperationLease" => check_operation_lease,
        "OperationLeaseRequest" => check_operation_lease_request,
        "OperationPhase" => check_operation_phase,
        "OperationQuery" => check_operation_query,
        "OperationStatus" => check_operation_status,
        "OperationUpdateRequest" => check_operation_update_request,
        "OriginCopiesAnswer" => check_origin_copies_answer,
        "OriginCopiesAnswerCopiesItem" => check_origin_copies_answer_copies_item,
        "OriginCopiesRequest" => check_origin_copies_request,
        "OriginCopyKey" => check_origin_copy_key,
        "OriginCopyPage" => check_origin_copy_page,
        "OriginId" => check_origin_id,
        "OriginMissingAnswer" => check_origin_missing_answer,
        "OriginMissingCopies" => check_origin_missing_copies,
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
        "RetiredIncarnations" => check_retired_incarnations,
        "RetiredRunsRequest" => check_retired_runs_request,
        "RetiredRunsSettled" => check_retired_runs_settled,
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
        "StoreHandoffAnswer" => check_store_handoff_answer,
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
    "EndedRunAnswer",
    "EndedRunOutcome",
    "EndedRunReport",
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
    "FeedEpoch",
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
    "KeptCopyAnswer",
    "KeptCopyQuery",
    "LifecyclePolicy",
    "LostArtifact",
    "LostArtifactPage",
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
    "NodeContact",
    "NodeContactQuery",
    "NodeContactState",
    "NodeContactStates",
    "NodeContacts",
    "NodeContactsRecorded",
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
    "NodeHeard",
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
    "NodeRetirement",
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
    "NodesHeard",
    "ObjectCompression",
    "ObjectCopyRef",
    "ObjectReachAnswer",
    "ObjectReachQuery",
    "OperationChanges",
    "OperationChildState",
    "OperationCreateRequest",
    "OperationEvent",
    "OperationEventBatch",
    "OperationFailureRequest",
    "OperationId",
    "OperationKind",
    "OperationKnown",
    "OperationLease",
    "OperationLeaseRequest",
    "OperationPhase",
    "OperationQuery",
    "OperationStatus",
    "OperationUpdateRequest",
    "OriginCopiesAnswer",
    "OriginCopiesAnswerCopiesItem",
    "OriginCopiesRequest",
    "OriginCopyKey",
    "OriginCopyPage",
    "OriginId",
    "OriginMissingAnswer",
    "OriginMissingCopies",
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
    "RetiredIncarnations",
    "RetiredRunsRequest",
    "RetiredRunsSettled",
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
    "StoreHandoffAnswer",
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
            "sandbox_ended",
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
    ("DeletedReason", &["killed", "expired", "host_lost"]),
    ("DiskAtime", &["noatime", "relatime"]),
    (
        "Disposition",
        &["applied", "not_applied", "gone", "indeterminate"],
    ),
    ("DistributionLevel", &["head", "hot", "disk", "full"]),
    ("EgressMode", &["native"]),
    ("EndedRunOutcome", &["settled", "pending"]),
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
            "not_capturable",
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
        &RE_23, &RE_24, &RE_25, &RE_26, &RE_27, &RE_28, &RE_29,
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

impl Validated for models::EndedRunAnswer {
    const NAME: &'static str = "EndedRunAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_ended_run_answer(value, &At::Root)
    }
}

impl Validated for models::EndedRunOutcome {
    const NAME: &'static str = "EndedRunOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_ended_run_outcome(value, &At::Root)
    }
}

impl Validated for models::EndedRunReport {
    const NAME: &'static str = "EndedRunReport";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_ended_run_report(value, &At::Root)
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

impl Validated for models::KeptCopyAnswer {
    const NAME: &'static str = "KeptCopyAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_kept_copy_answer(value, &At::Root)
    }
}

impl Validated for models::KeptCopyQuery {
    const NAME: &'static str = "KeptCopyQuery";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_kept_copy_query(value, &At::Root)
    }
}

impl Validated for models::LifecyclePolicy {
    const NAME: &'static str = "LifecyclePolicy";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_lifecycle_policy(value, &At::Root)
    }
}

impl Validated for models::LostArtifact {
    const NAME: &'static str = "LostArtifact";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_lost_artifact(value, &At::Root)
    }
}

impl Validated for models::LostArtifactPage {
    const NAME: &'static str = "LostArtifactPage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_lost_artifact_page(value, &At::Root)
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

impl Validated for models::NodeContact {
    const NAME: &'static str = "NodeContact";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_contact(value, &At::Root)
    }
}

impl Validated for models::NodeContactQuery {
    const NAME: &'static str = "NodeContactQuery";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_contact_query(value, &At::Root)
    }
}

impl Validated for models::NodeContactState {
    const NAME: &'static str = "NodeContactState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_contact_state(value, &At::Root)
    }
}

impl Validated for models::NodeContactStates {
    const NAME: &'static str = "NodeContactStates";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_contact_states(value, &At::Root)
    }
}

impl Validated for models::NodeContacts {
    const NAME: &'static str = "NodeContacts";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_contacts(value, &At::Root)
    }
}

impl Validated for models::NodeContactsRecorded {
    const NAME: &'static str = "NodeContactsRecorded";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_contacts_recorded(value, &At::Root)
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

impl Validated for models::NodeHeard {
    const NAME: &'static str = "NodeHeard";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_heard(value, &At::Root)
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

impl Validated for models::NodeRetirement {
    const NAME: &'static str = "NodeRetirement";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_retirement(value, &At::Root)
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

impl Validated for models::NodesHeard {
    const NAME: &'static str = "NodesHeard";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_nodes_heard(value, &At::Root)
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

impl Validated for models::OperationChanges {
    const NAME: &'static str = "OperationChanges";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_changes(value, &At::Root)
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

impl Validated for models::OperationKnown {
    const NAME: &'static str = "OperationKnown";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_known(value, &At::Root)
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

impl Validated for models::OperationQuery {
    const NAME: &'static str = "OperationQuery";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_query(value, &At::Root)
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

impl Validated for models::OriginCopyPage {
    const NAME: &'static str = "OriginCopyPage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_origin_copy_page(value, &At::Root)
    }
}

impl Validated for models::OriginMissingAnswer {
    const NAME: &'static str = "OriginMissingAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_origin_missing_answer(value, &At::Root)
    }
}

impl Validated for models::OriginMissingCopies {
    const NAME: &'static str = "OriginMissingCopies";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_origin_missing_copies(value, &At::Root)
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

impl Validated for models::RetiredIncarnations {
    const NAME: &'static str = "RetiredIncarnations";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_retired_incarnations(value, &At::Root)
    }
}

impl Validated for models::RetiredRunsRequest {
    const NAME: &'static str = "RetiredRunsRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_retired_runs_request(value, &At::Root)
    }
}

impl Validated for models::RetiredRunsSettled {
    const NAME: &'static str = "RetiredRunsSettled";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_retired_runs_settled(value, &At::Root)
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

impl Validated for models::StoreHandoffAnswer {
    const NAME: &'static str = "StoreHandoffAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_handoff_answer(value, &At::Root)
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
static RE_6: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f-]+$").ok());
static RE_7: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^/").ok());
static RE_8: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z][a-z0-9_-]{0,63}$").ok());
static RE_9: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$").ok());
static RE_10: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._-]{1,64}$").ok());
static RE_11: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$").ok());
static RE_12: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$").ok());
static RE_13: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9.-]*$").ok());
static RE_14: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$").ok());
static RE_15: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[1-9][0-9]{0,18}$").ok());
static RE_16: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[a-z0-9]{8}$").ok());
static RE_17: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^(objects|roots)/").ok());
static RE_18: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(blobs/(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})|roots/sha256:[0-9a-f]{64})$").ok()
});
static RE_19: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})$").ok()
});
static RE_20: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[1-9][0-9]{0,19}$").ok());
static RE_21: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}$").ok());
static RE_22: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{16}$").ok());
static RE_23: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]+$").ok());
static RE_24: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,127}$").ok());
static RE_25: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^(0|[1-9][0-9]{0,19})$").ok());
static RE_26: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$").ok());
static RE_27: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9A-Za-z._+-]+$").ok());
static RE_28: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,63}$").ok());
static RE_29: LazyLock<Option<Regex>> =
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
    refuse(missing(v, "more"), at, "missing field more")?;
    for (k10, x11) in v.as_object().into_iter().flatten() {
        let at12 = &At::Key(at, k10);
        match k10.as_str() {
            "pruned" => {
                refuse(!(is_integer(x11)), at12, "not integer")?;
                refuse(below(x11, 0), at12, "below 0")?;
            }
            "more" => {
                refuse(!(x11.is_boolean()), at12, "not boolean")?;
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
            Some(
                "publication_failed"
                    | "resumed"
                    | "sandbox_ended"
                    | "expired"
                    | "not_converging"
                    | "target_failed"
            )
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
            "resume_wanted" => {
                refuse(!(x69.is_boolean()), at70, "not boolean")?;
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
    refuse(missing(v, "limit"), at, "missing field limit")?;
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
            "after" => {
                refuse(!(x94.is_string()), at95, "not string")?;
                refuse(chars_above(x94, 128), at95, "longer than 128 characters")?;
            }
            "limit" => {
                refuse(!(is_integer(x94)), at95, "not integer")?;
                refuse(below(x94, 1), at95, "below 1")?;
                refuse(above(x94, 1024), at95, "above 1024")?;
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
            "fork_virt" => {
                check_tenant_virt(x165, at166)?;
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
        !(matches!(v.as_str(), Some("killed" | "expired" | "host_lost"))),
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

fn check_ended_run_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k187, x188) in v.as_object().into_iter().flatten() {
        let at189 = &At::Key(at, k187);
        match k187.as_str() {
            "outcome" => {
                check_ended_run_outcome(x188, at189)?;
            }
            _ => {
                return at189.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_ended_run_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("settled" | "pending"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_ended_run_report(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(
        missing(v, "kill_operation_id"),
        at,
        "missing field kill_operation_id",
    )?;
    refuse(
        missing(v, "commit_may_land"),
        at,
        "missing field commit_may_land",
    )?;
    for (k190, x191) in v.as_object().into_iter().flatten() {
        let at192 = &At::Key(at, k190);
        match k190.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x191, at192)?;
            }
            "tenancy" => {
                check_tenancy(x191, at192)?;
            }
            "kill_operation_id" => {
                let matched = usize::from(check_operation_id(x191, at192).is_ok())
                    + usize::from(x191.is_null());
                refuse(
                    matched != 1,
                    at192,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "commit_may_land" => {
                refuse(!(x191.is_boolean()), at192, "not boolean")?;
            }
            _ => {
                return at192.fail("unknown field");
            }
        }
    }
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
    for (k193, x194) in v.as_object().into_iter().flatten() {
        let at195 = &At::Key(at, k193);
        match k193.as_str() {
            "epoch" => {
                refuse(!(x194.is_string()), at195, "not string")?;
                refuse(!fits(&RE_4, x194), at195, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x194)), at195, "not integer")?;
                refuse(below(x194, 0), at195, "below 0")?;
            }
            "names" => {
                refuse(!(x194.is_array()), at195, "not array")?;
                refuse(items_above(x194, 128), at195, "more than 128 items")?;
                for (i, x196) in x194.as_array().into_iter().flatten().enumerate() {
                    let at197 = &At::Index(at195, i);
                    refuse(!(x196.is_string()), at197, "not string")?;
                }
            }
            "agent_applied" => {
                refuse(!(x194.is_boolean()), at195, "not boolean")?;
            }
            "file_applied" => {
                refuse(!(x194.is_boolean()), at195, "not boolean")?;
            }
            "envd_applied" => {
                refuse(!(x194.is_boolean()), at195, "not boolean")?;
            }
            "operation_id" => {
                refuse(!(x194.is_string()), at195, "not string")?;
                refuse(!fits(&RE_4, x194), at195, "does not match ^[0-9a-f]{32}$")?;
            }
            "failure" => {
                refuse(!(x194.is_string()), at195, "not string")?;
                refuse(
                    chars_above(x194, 4096),
                    at195,
                    "longer than 4096 characters",
                )?;
            }
            "reader_gid" => {
                refuse(!(is_integer(x194)), at195, "not integer")?;
                refuse(below(x194, 0), at195, "below 0")?;
                refuse(above(x194, 4294967294), at195, "above 4294967294")?;
            }
            _ => {
                return at195.fail("unknown field");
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
    for (k198, x199) in v.as_object().into_iter().flatten() {
        let at200 = &At::Key(at, k198);
        match k198.as_str() {
            "node_id" => {
                check_node_id(x199, at200)?;
            }
            "instance_uid" => {
                check_instance_uid(x199, at200)?;
            }
            "state" => {
                check_evacuation_state(x199, at200)?;
            }
            "started_at" => {
                refuse(!(is_integer(x199)), at200, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x199)), at200, "not integer")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x199, at200)?;
            }
            "updated_at" => {
                refuse(!(is_integer(x199)), at200, "not integer")?;
            }
            "started" => {
                refuse(!(is_integer(x199)), at200, "not integer")?;
                refuse(below(x199, 0), at200, "below 0")?;
            }
            "remaining" => {
                let matched = usize::from(check_evacuation_m1(x199, at200).is_ok())
                    + usize::from(x199.is_null());
                refuse(
                    matched != 1,
                    at200,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "observed_at" => {
                let matched = usize::from(check_evacuation_m2(x199, at200).is_ok())
                    + usize::from(x199.is_null());
                refuse(
                    matched != 1,
                    at200,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "failures" => {
                refuse(!(x199.is_array()), at200, "not array")?;
                refuse(items_above(x199, 1024), at200, "more than 1024 items")?;
                for (i, x201) in x199.as_array().into_iter().flatten().enumerate() {
                    let at202 = &At::Index(at200, i);
                    check_evacuation_failure(x201, at202)?;
                }
            }
            "failures_dropped" => {
                refuse(!(is_integer(x199)), at200, "not integer")?;
                refuse(below(x199, 0), at200, "below 0")?;
            }
            "admission_open_since" => {
                let matched = usize::from(check_evacuation_m3(x199, at200).is_ok())
                    + usize::from(x199.is_null());
                refuse(
                    matched != 1,
                    at200,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at200.fail("unknown field");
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
    for (k203, x204) in v.as_object().into_iter().flatten() {
        let at205 = &At::Key(at, k203);
        match k203.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x204, at205)?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x204, at205)?;
            }
            "reason" => {
                check_migration_reason(x204, at205)?;
            }
            "migration_id" => {
                let matched = usize::from(check_operation_id(x204, at205).is_ok())
                    + usize::from(x204.is_null());
                refuse(
                    matched != 1,
                    at205,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x204, at205).is_ok())
                    + usize::from(x204.is_null());
                refuse(
                    matched != 1,
                    at205,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "at" => {
                refuse(!(is_integer(x204)), at205, "not integer")?;
            }
            _ => {
                return at205.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "evacuations"), at, "missing field evacuations")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k206, x207) in v.as_object().into_iter().flatten() {
        let at208 = &At::Key(at, k206);
        match k206.as_str() {
            "evacuations" => {
                refuse(!(x207.is_array()), at208, "not array")?;
                for (i, x209) in x207.as_array().into_iter().flatten().enumerate() {
                    let at210 = &At::Index(at208, i);
                    check_evacuation(x209, at210)?;
                }
            }
            "next" => {
                let matched =
                    usize::from(check_node_id(x207, at208).is_ok()) + usize::from(x207.is_null());
                refuse(
                    matched != 1,
                    at208,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at208.fail("unknown field");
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
    for (k211, x212) in v.as_object().into_iter().flatten() {
        let at213 = &At::Key(at, k211);
        match k211.as_str() {
            "instance_uid" => {
                check_instance_uid(x212, at213)?;
            }
            "state" => {
                check_evacuation_state(x212, at213)?;
            }
            "started" => {
                refuse(!(is_integer(x212)), at213, "not integer")?;
                refuse(below(x212, 0), at213, "below 0")?;
            }
            "remaining" => {
                let matched = usize::from(check_evacuation_progress_m1(x212, at213).is_ok())
                    + usize::from(x212.is_null());
                refuse(
                    matched != 1,
                    at213,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "observed_at" => {
                let matched = usize::from(check_evacuation_progress_m2(x212, at213).is_ok())
                    + usize::from(x212.is_null());
                refuse(
                    matched != 1,
                    at213,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "failures" => {
                refuse(!(x212.is_array()), at213, "not array")?;
                refuse(items_above(x212, 1024), at213, "more than 1024 items")?;
                for (i, x214) in x212.as_array().into_iter().flatten().enumerate() {
                    let at215 = &At::Index(at213, i);
                    check_evacuation_failure(x214, at215)?;
                }
            }
            "failures_dropped" => {
                refuse(!(is_integer(x212)), at213, "not integer")?;
                refuse(below(x212, 0), at213, "below 0")?;
            }
            "admission_open_since" => {
                let matched = usize::from(check_evacuation_progress_m3(x212, at213).is_ok())
                    + usize::from(x212.is_null());
                refuse(
                    matched != 1,
                    at213,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at213.fail("unknown field");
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
    for (k216, x217) in v.as_object().into_iter().flatten() {
        let at218 = &At::Key(at, k216);
        match k216.as_str() {
            "node_id" => {
                check_node_id(x217, at218)?;
            }
            "deadline_secs" => {
                refuse(!(is_integer(x217)), at218, "not integer")?;
                refuse(below(x217, 1), at218, "below 1")?;
                refuse(above(x217, 604800), at218, "above 604800")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x217, at218)?;
            }
            _ => {
                return at218.fail("unknown field");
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
    for (k219, x220) in v.as_object().into_iter().flatten() {
        let at221 = &At::Key(at, k219);
        match k219.as_str() {
            "node_id" => {
                check_node_id(x220, at221)?;
            }
            "instance_uid" => {
                check_instance_uid(x220, at221)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x220)), at221, "not integer")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x220, at221)?;
            }
            _ => {
                return at221.fail("unknown field");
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
    for (k222, x223) in v.as_object().into_iter().flatten() {
        let at224 = &At::Key(at, k222);
        match k222.as_str() {
            "kind" => {
                refuse(!(x223.is_string()), at224, "not string")?;
                refuse(
                    !(matches!(x223.as_str(), Some("exec"))),
                    at224,
                    "not a value of the enumeration",
                )?;
            }
            "argv" => {
                refuse(!(x223.is_array()), at224, "not array")?;
                refuse(items_below(x223, 1), at224, "fewer than 1 items")?;
                refuse(items_above(x223, 256), at224, "more than 256 items")?;
                for (i, x225) in x223.as_array().into_iter().flatten().enumerate() {
                    let at226 = &At::Index(at224, i);
                    refuse(!(x225.is_string()), at226, "not string")?;
                    refuse(chars_below(x225, 1), at226, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x225, 4096),
                        at226,
                        "longer than 4096 characters",
                    )?;
                }
            }
            _ => {
                return at224.fail("unknown field");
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
    for (k227, x228) in v.as_object().into_iter().flatten() {
        let at229 = &At::Key(at, k227);
        match k227.as_str() {
            "operations" => {
                refuse(!(x228.is_array()), at229, "not array")?;
                for (i, x230) in x228.as_array().into_iter().flatten().enumerate() {
                    let at231 = &At::Index(at229, i);
                    check_internal_operation_view(x230, at231)?;
                }
            }
            "next" => {
                refuse(
                    !(x228.is_string() || x228.is_null()),
                    at229,
                    "not string or null",
                )?;
            }
            _ => {
                return at229.fail("unknown field");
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

fn check_feed_epoch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 64), at, "longer than 64 characters")?;
    refuse(!fits(&RE_6, v), at, "does not match ^[0-9a-f-]+$")?;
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
    for (k232, x233) in v.as_object().into_iter().flatten() {
        let at234 = &At::Key(at, k232);
        match k232.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
                refuse(above(x233, 1000), at234, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
                refuse(above(x233, 1000), at234, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
                refuse(above(x233, 1000), at234, "above 1000")?;
            }
            _ => {
                return at234.fail("unknown field");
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
    for (k235, x236) in v.as_object().into_iter().flatten() {
        let at237 = &At::Key(at, k235);
        match k235.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x236)), at237, "not integer")?;
                refuse(below(x236, 0), at237, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x236)), at237, "not integer")?;
                refuse(below(x236, 0), at237, "below 0")?;
            }
            "rescued" => {
                refuse(!(x236.is_boolean()), at237, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x236.is_boolean()), at237, "not boolean")?;
            }
            _ => {
                return at237.fail("unknown field");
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
    for (k238, x239) in v.as_object().into_iter().flatten() {
        let at240 = &At::Key(at, k238);
        match k238.as_str() {
            "total_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "page_tables_bytes" => {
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
    for (k241, x242) in v.as_object().into_iter().flatten() {
        let at243 = &At::Key(at, k241);
        match k241.as_str() {
            "pid" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 1), at243, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "state" => {
                refuse(!(x242.is_string()), at243, "not string")?;
                refuse(chars_above(x242, 1), at243, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x242.is_string()), at243, "not string")?;
                refuse(chars_above(x242, 64), at243, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, -1000), at243, "below -1000")?;
                refuse(above(x242, 1000), at243, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x242.is_string()), at243, "not string")?;
                refuse(chars_above(x242, 256), at243, "longer than 256 characters")?;
            }
            _ => {
                return at243.fail("unknown field");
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
    for (k244, x245) in v.as_object().into_iter().flatten() {
        let at246 = &At::Key(at, k244);
        match k244.as_str() {
            "seq" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "trigger" => {
                refuse(!(x245.is_string()), at246, "not string")?;
                refuse(
                    !(matches!(x245.as_str(), Some("timer" | "event"))),
                    at246,
                    "not a value of the enumeration",
                )?;
            }
            "period_ms" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "truncated" => {
                refuse(!(x245.is_boolean()), at246, "not boolean")?;
            }
            "cpu" => {
                check_guest_diagnostic_cpu(x245, at246)?;
            }
            "memory" => {
                check_guest_diagnostic_memory(x245, at246)?;
            }
            "workload" => {
                check_guest_diagnostic_workload(x245, at246)?;
            }
            "guard" => {
                check_guest_diagnostic_guard(x245, at246)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "top" => {
                refuse(!(x245.is_array()), at246, "not array")?;
                refuse(items_above(x245, 64), at246, "more than 64 items")?;
                for (i, x247) in x245.as_array().into_iter().flatten().enumerate() {
                    let at248 = &At::Index(at246, i);
                    check_guest_diagnostic_process(x247, at248)?;
                }
            }
            "kills" => {
                refuse(!(x245.is_array()), at246, "not array")?;
                refuse(items_above(x245, 32), at246, "more than 32 items")?;
                for (i, x249) in x245.as_array().into_iter().flatten().enumerate() {
                    let at250 = &At::Index(at246, i);
                    check_guest_oom_kill(x249, at250)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x245.is_array()), at246, "not array")?;
                refuse(items_above(x245, 32), at246, "more than 32 items")?;
                for (i, x251) in x245.as_array().into_iter().flatten().enumerate() {
                    let at252 = &At::Index(at246, i);
                    refuse(!(x251.is_string()), at252, "not string")?;
                    refuse(chars_above(x251, 256), at252, "longer than 256 characters")?;
                }
            }
            _ => {
                return at246.fail("unknown field");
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
    for (k253, x254) in v.as_object().into_iter().flatten() {
        let at255 = &At::Key(at, k253);
        match k253.as_str() {
            "current_bytes" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "oom_kills" => {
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

fn check_guest_hook_run(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "point"), at, "missing field point")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "at_unix_ms"), at, "missing field at_unix_ms")?;
    refuse(missing(v, "duration_ms"), at, "missing field duration_ms")?;
    for (k256, x257) in v.as_object().into_iter().flatten() {
        let at258 = &At::Key(at, k256);
        match k256.as_str() {
            "point" => {
                refuse(!(x257.is_string()), at258, "not string")?;
                refuse(
                    !(matches!(x257.as_str(), Some("before_checkpoint" | "after_restore"))),
                    at258,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                refuse(!(x257.is_string()), at258, "not string")?;
                refuse(
                    !(matches!(
                        x257.as_str(),
                        Some("checkpoint" | "restored" | "source_resumed")
                    )),
                    at258,
                    "not a value of the enumeration",
                )?;
            }
            "outcome" => {
                refuse(!(x257.is_string()), at258, "not string")?;
                refuse(
                    !(matches!(
                        x257.as_str(),
                        Some("passed" | "failed" | "timed_out" | "started")
                    )),
                    at258,
                    "not a value of the enumeration",
                )?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            "duration_ms" => {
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

fn check_guest_network_shape(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "egress_mode"), at, "missing field egress_mode")?;
    refuse(
        missing(v, "adapter_profile_version"),
        at,
        "missing field adapter_profile_version",
    )?;
    for (k259, x260) in v.as_object().into_iter().flatten() {
        let at261 = &At::Key(at, k259);
        match k259.as_str() {
            "egress_mode" => {
                check_egress_mode(x260, at261)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x260)), at261, "not integer")?;
                refuse(below(x260, 1), at261, "below 1")?;
            }
            _ => {
                return at261.fail("unknown field");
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
    for (k262, x263) in v.as_object().into_iter().flatten() {
        let at264 = &At::Key(at, k262);
        match k262.as_str() {
            "pid" => {
                refuse(!(is_integer(x263)), at264, "not integer")?;
                refuse(below(x263, 1), at264, "below 1")?;
            }
            "process" => {
                refuse(!(x263.is_string()), at264, "not string")?;
                refuse(chars_above(x263, 64), at264, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x263)), at264, "not integer")?;
                refuse(below(x263, 0), at264, "below 0")?;
            }
            "scope" => {
                refuse(!(x263.is_string()), at264, "not string")?;
                refuse(
                    !(matches!(x263.as_str(), Some("cgroup" | "guest" | "early"))),
                    at264,
                    "not a value of the enumeration",
                )?;
            }
            "rss_bytes" => {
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
    for (k265, x266) in v.as_object().into_iter().flatten() {
        let at267 = &At::Key(at, k265);
        match k265.as_str() {
            "name" => {
                refuse(!(x266.is_string()), at267, "not string")?;
                refuse(chars_below(x266, 1), at267, "shorter than 1 characters")?;
                refuse(chars_above(x266, 128), at267, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x266.is_boolean()), at267, "not boolean")?;
            }
            "restarts" => {
                refuse(!(is_integer(x266)), at267, "not integer")?;
                refuse(below(x266, 0), at267, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x266)), at267, "not integer")?;
                refuse(below(x266, 0), at267, "below 0")?;
            }
            "last_end" => {
                check_guest_supervised_end(x266, at267)?;
            }
            _ => {
                return at267.fail("unknown field");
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
    for (k268, x269) in v.as_object().into_iter().flatten() {
        let at270 = &At::Key(at, k268);
        match k268.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x269)), at270, "not integer")?;
                refuse(below(x269, -1), at270, "below -1")?;
                refuse(above(x269, 255), at270, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x269.is_boolean()), at270, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x269.is_boolean()), at270, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x269)), at270, "not integer")?;
                refuse(below(x269, 0), at270, "below 0")?;
            }
            _ => {
                return at270.fail("unknown field");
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
    for (k271, x272) in v.as_object().into_iter().flatten() {
        let at273 = &At::Key(at, k271);
        match k271.as_str() {
            "expect_tenancy" => {
                check_tenancy(x272, at273)?;
            }
            "target" => {
                check_node_instance_key(x272, at273)?;
            }
            "operation_id" => {
                check_operation_id(x272, at273)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x272)), at273, "not integer")?;
            }
            "source_closed" => {
                refuse(!(x272.is_boolean()), at273, "not boolean")?;
            }
            _ => {
                return at273.fail("unknown field");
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
            "lease_until" => {
                refuse(!(is_integer(x275)), at276, "not integer")?;
            }
            _ => {
                return at276.fail("unknown field");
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
    for (k277, x278) in v.as_object().into_iter().flatten() {
        let at279 = &At::Key(at, k277);
        match k277.as_str() {
            "commit" => {
                check_archive_commit_request(x278, at279)?;
            }
            "handoff" => {
                check_handoff_plan(x278, at279)?;
            }
            "peers" => {
                check_peer_held(x278, at279)?;
            }
            "source_ms" => {
                refuse(!(is_integer(x278)), at279, "not integer")?;
                refuse(below(x278, 0), at279, "below 0")?;
            }
            _ => {
                return at279.fail("unknown field");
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
    for (k280, x281) in v.as_object().into_iter().flatten() {
        let at282 = &At::Key(at, k280);
        match k280.as_str() {
            "owner" => {
                check_node_instance_key(x281, at282)?;
            }
            "tenancy" => {
                check_tenancy(x281, at282)?;
            }
            "operation_id" => {
                check_operation_id(x281, at282)?;
            }
            "mode" => {
                check_handoff_adopted_mode(x281, at282)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x281, at282).is_ok())
                    + usize::from(x281.is_null());
                refuse(
                    matched != 1,
                    at282,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "activated_at_ms" => {
                refuse(!(is_integer(x281)), at282, "not integer")?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_handoff_confirm_request_m1(x281, at282).is_ok())
                    + usize::from(x281.is_null());
                refuse(
                    matched != 1,
                    at282,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at282.fail("unknown field");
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
    for (k283, x284) in v.as_object().into_iter().flatten() {
        let at285 = &At::Key(at, k283);
        match k283.as_str() {
            "kind" => {
                refuse(!(x284.is_string()), at285, "not string")?;
                refuse(
                    !(matches!(x284.as_str(), Some("paused"))),
                    at285,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at285.fail("unknown field");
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
    for (k286, x287) in v.as_object().into_iter().flatten() {
        let at288 = &At::Key(at, k286);
        match k286.as_str() {
            "migration_id" => {
                check_operation_id(x287, at288)?;
            }
            "target" => {
                check_node_instance_key(x287, at288)?;
            }
            "restore_operation_id" => {
                check_operation_id(x287, at288)?;
            }
            "mode" => {
                check_handoff_mode(x287, at288)?;
            }
            "restore_lease_secs" => {
                refuse(!(is_integer(x287)), at288, "not integer")?;
                refuse(below(x287, 60), at288, "below 60")?;
                refuse(above(x287, 3600), at288, "above 3600")?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x287)), at288, "not integer")?;
                refuse(below(x287, 2), at288, "below 2")?;
                refuse(above(x287, 16), at288, "above 16")?;
            }
            "retry_window_secs" => {
                refuse(!(is_integer(x287)), at288, "not integer")?;
                refuse(below(x287, 1), at288, "below 1")?;
                refuse(above(x287, 86400), at288, "above 86400")?;
            }
            "restore_plan" => {
                check_handoff_restore_plan(x287, at288)?;
            }
            _ => {
                return at288.fail("unknown field");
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
    for (k289, x290) in v.as_object().into_iter().flatten() {
        let at291 = &At::Key(at, k289);
        match k289.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x290, at291)?;
            }
            "migration_id" => {
                check_operation_id(x290, at291)?;
            }
            "source" => {
                check_node_instance_key(x290, at291)?;
            }
            "artifact_id" => {
                check_artifact_id(x290, at291)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x290, at291)?;
            }
            "mode" => {
                check_handoff_expiry_mode(x290, at291)?;
            }
            "expires_at_ms" => {
                refuse(
                    !(is_integer(x290) || x290.is_null()),
                    at291,
                    "not integer or null",
                )?;
            }
            "expiry_action" => {
                let matched = usize::from(check_expiry_action(x290, at291).is_ok())
                    + usize::from(x290.is_null());
                refuse(
                    matched != 1,
                    at291,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x290)), at291, "not integer")?;
            }
            "retry_until_ms" => {
                refuse(!(is_integer(x290)), at291, "not integer")?;
            }
            "attempts" => {
                refuse(!(x290.is_array()), at291, "not array")?;
                for (i, x292) in x290.as_array().into_iter().flatten().enumerate() {
                    let at293 = &At::Index(at291, i);
                    check_handoff_attempt(x292, at293)?;
                }
            }
            "restore_plan" => {
                check_handoff_restore_plan(x290, at291)?;
            }
            "anchor" => {
                check_sandbox_anchor(x290, at291)?;
            }
            "peers" => {
                check_peer_held(x290, at291)?;
            }
            _ => {
                return at291.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_recovery_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "recoveries"), at, "missing field recoveries")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k294, x295) in v.as_object().into_iter().flatten() {
        let at296 = &At::Key(at, k294);
        match k294.as_str() {
            "recoveries" => {
                refuse(!(x295.is_array()), at296, "not array")?;
                for (i, x297) in x295.as_array().into_iter().flatten().enumerate() {
                    let at298 = &At::Index(at296, i);
                    check_handoff_recovery(x297, at298)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x295, at296).is_ok())
                    + usize::from(x295.is_null());
                refuse(
                    matched != 1,
                    at296,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at296.fail("unknown field");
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
    for (k299, x300) in v.as_object().into_iter().flatten() {
        let at301 = &At::Key(at, k299);
        match k299.as_str() {
            "operation_digest" => {
                check_manifest_digest(x300, at301)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x300, at301)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x300, at301)?;
            }
            "network_authority" => {
                check_node_network_authority(x300, at301)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x300)), at301, "not integer")?;
                refuse(below(x300, 0), at301, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x300, at301)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x300, at301)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x300, at301)?;
            }
            _ => {
                return at301.fail("unknown field");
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
    for (k302, x303) in v.as_object().into_iter().flatten() {
        let at304 = &At::Key(at, k302);
        match k302.as_str() {
            "migration_id" => {
                check_operation_id(x303, at304)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x303, at304)?;
            }
            "artifact_id" => {
                check_artifact_id(x303, at304)?;
            }
            "round" => {
                refuse(!(is_integer(x303)), at304, "not integer")?;
                refuse(below(x303, 1), at304, "below 1")?;
            }
            "memory_chain" => {
                check_blob_digest(x303, at304)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x303)), at304, "not integer")?;
                refuse(below(x303, 0), at304, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x303, at304)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x303, at304)?;
            }
            _ => {
                return at304.fail("unknown field");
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
    for (k305, x306) in v.as_object().into_iter().flatten() {
        let at307 = &At::Key(at, k305);
        match k305.as_str() {
            "max_rounds" => {
                refuse(!(is_integer(x306)), at307, "not integer")?;
                refuse(below(x306, 1), at307, "below 1")?;
                refuse(above(x306, 32), at307, "above 32")?;
            }
            "residual_mib" => {
                refuse(!(is_integer(x306)), at307, "not integer")?;
                refuse(below(x306, 1), at307, "below 1")?;
                refuse(above(x306, 65536), at307, "above 65536")?;
            }
            "residual_ms" => {
                refuse(!(is_integer(x306)), at307, "not integer")?;
                refuse(below(x306, 1), at307, "below 1")?;
                refuse(above(x306, 60000), at307, "above 60000")?;
            }
            "budget_secs" => {
                refuse(!(is_integer(x306)), at307, "not integer")?;
                refuse(below(x306, 1), at307, "below 1")?;
                refuse(above(x306, 600), at307, "above 600")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x306, at307)?;
            }
            _ => {
                return at307.fail("unknown field");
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
    for (k308, x309) in v.as_object().into_iter().flatten() {
        let at310 = &At::Key(at, k308);
        match k308.as_str() {
            "kind" => {
                refuse(!(x309.is_string()), at310, "not string")?;
                refuse(
                    !(matches!(x309.as_str(), Some("running"))),
                    at310,
                    "not a value of the enumeration",
                )?;
            }
            "stop_timeout_secs" => {
                refuse(!(is_integer(x309)), at310, "not integer")?;
                refuse(below(x309, 1), at310, "below 1")?;
                refuse(above(x309, 3600), at310, "above 3600")?;
            }
            "rounds" => {
                check_handoff_rounds(x309, at310)?;
            }
            _ => {
                return at310.fail("unknown field");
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
    for (k311, x312) in v.as_object().into_iter().flatten() {
        let at313 = &At::Key(at, k311);
        match k311.as_str() {
            "artifact_id" => {
                check_artifact_id(x312, at313)?;
            }
            "kind" => {
                check_artifact_kind(x312, at313)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x312, at313)?;
            }
            "tenant_id" => {
                check_tenant_id(x312, at313)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x312.is_string()), at313, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x312.is_string()), at313, "not string")?;
                refuse(chars_below(x312, 1), at313, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x312, at313)?;
            }
            "agent_wire" => {
                check_agent_wire(x312, at313)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x312, at313).is_ok())
                    + usize::from(x312.is_null());
                refuse(
                    matched != 1,
                    at313,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x312, at313)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x312)), at313, "not integer")?;
                refuse(below(x312, 1), at313, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x312)), at313, "not integer")?;
                refuse(below(x312, 1), at313, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x312)), at313, "not integer")?;
                refuse(below(x312, 1), at313, "below 1")?;
            }
            "root" => {
                check_blob_digest(x312, at313)?;
            }
            "holders" => {
                refuse(!(x312.is_array()), at313, "not array")?;
                refuse(items_below(x312, 1), at313, "fewer than 1 items")?;
                refuse(items_above(x312, 16), at313, "more than 16 items")?;
                for (i, x314) in x312.as_array().into_iter().flatten().enumerate() {
                    let at315 = &At::Index(at313, i);
                    check_peer_holder(x314, at315)?;
                }
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x312, at313).is_ok())
                    + usize::from(x312.is_null());
                refuse(
                    matched != 1,
                    at313,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x312, at313).is_ok())
                    + usize::from(x312.is_null());
                refuse(
                    matched != 1,
                    at313,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at313.fail("unknown field");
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
    for (k316, x317) in v.as_object().into_iter().flatten() {
        let at318 = &At::Key(at, k316);
        match k316.as_str() {
            "kind" => {
                refuse(!(x317.is_string()), at318, "not string")?;
                refuse(
                    !(matches!(x317.as_str(), Some("http"))),
                    at318,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x317)), at318, "not integer")?;
                refuse(below(x317, 1), at318, "below 1")?;
                refuse(above(x317, 65535), at318, "above 65535")?;
            }
            "path" => {
                refuse(!(x317.is_string()), at318, "not string")?;
                refuse(
                    chars_above(x317, 2048),
                    at318,
                    "longer than 2048 characters",
                )?;
                refuse(!fits(&RE_7, x317), at318, "does not match ^/")?;
            }
            _ => {
                return at318.fail("unknown field");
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
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k319, x320) in v.as_object().into_iter().flatten() {
        let at321 = &At::Key(at, k319);
        match k319.as_str() {
            "next" => {
                refuse(
                    !(x320.is_string() || x320.is_null()),
                    at321,
                    "not string or null",
                )?;
            }
            "artifacts" => {
                refuse(!(x320.is_array()), at321, "not array")?;
                for (i, x322) in x320.as_array().into_iter().flatten().enumerate() {
                    let at323 = &At::Index(at321, i);
                    check_internal_artifact_record(x322, at323)?;
                }
            }
            _ => {
                return at321.fail("unknown field");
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
    for (k324, x325) in v.as_object().into_iter().flatten() {
        let at326 = &At::Key(at, k324);
        match k324.as_str() {
            "artifact_id" => {
                check_artifact_id(x325, at326)?;
            }
            "tenant_id" => {
                check_tenant_id(x325, at326)?;
            }
            "created_by" => {
                refuse(!(x325.is_string()), at326, "not string")?;
            }
            "kind" => {
                check_artifact_kind(x325, at326)?;
            }
            "state" => {
                check_artifact_state(x325, at326)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "compatibility_fingerprint" => {
                refuse(
                    !(x325.is_string() || x325.is_null()),
                    at326,
                    "not string or null",
                )?;
            }
            "cpu_template" => {
                refuse(
                    !(x325.is_string() || x325.is_null()),
                    at326,
                    "not string or null",
                )?;
                refuse(chars_below(x325, 1), at326, "shorter than 1 characters")?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "agent_wire" => {
                let matched = usize::from(check_agent_wire(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                let matched = usize::from(check_boot_fingerprint(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x325) || x325.is_null()),
                    at326,
                    "not integer or null",
                )?;
                refuse(below(x325, 1), at326, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x325) || x325.is_null()),
                    at326,
                    "not integer or null",
                )?;
                refuse(below(x325, 1), at326, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x325) || x325.is_null()),
                    at326,
                    "not integer or null",
                )?;
                refuse(below(x325, 1), at326, "below 1")?;
            }
            "parent_id" => {
                let matched = usize::from(check_artifact_id(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "refcount" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "durable_locations" => {
                refuse(!(x325.is_array()), at326, "not array")?;
                refuse(!unique(x325), at326, "items repeat")?;
                for (i, x327) in x325.as_array().into_iter().flatten().enumerate() {
                    let at328 = &At::Index(at326, i);
                    refuse(!(x327.is_string()), at328, "not string")?;
                }
            }
            "held" => {
                check_peer_held(x325, at326)?;
            }
            "toolkit" => {
                check_store_toolkit_body(x325, at326)?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "object_digests" => {
                refuse(!(x325.is_array()), at326, "not array")?;
                refuse(!unique(x325), at326, "items repeat")?;
                for (i, x329) in x325.as_array().into_iter().flatten().enumerate() {
                    let at330 = &At::Index(at326, i);
                    check_origin_object_name(x329, at330)?;
                }
            }
            "grants" => {
                refuse(!(x325.is_array()), at326, "not array")?;
                refuse(items_above(x325, 1024), at326, "more than 1024 items")?;
                refuse(!unique(x325), at326, "items repeat")?;
                for (i, x331) in x325.as_array().into_iter().flatten().enumerate() {
                    let at332 = &At::Index(at326, i);
                    check_tenant_id(x331, at332)?;
                }
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "origin" => {
                let matched = usize::from(check_node_instance_key(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "recovery" => {
                let matched = usize::from(check_recovery_binding(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready_revision" => {
                refuse(
                    !(is_integer(x325) || x325.is_null()),
                    at326,
                    "not integer or null",
                )?;
                refuse(below(x325, 1), at326, "below 1")?;
            }
            "deleted_at" => {
                refuse(
                    !(is_integer(x325) || x325.is_null()),
                    at326,
                    "not integer or null",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
            }
            _ => {
                return at326.fail("unknown field");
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
    for (k333, x334) in v.as_object().into_iter().flatten() {
        let at335 = &At::Key(at, k333);
        match k333.as_str() {
            "code" => {
                check_internal_error_code(x334, at335)?;
            }
            "message" => {
                refuse(!(x334.is_string()), at335, "not string")?;
            }
            "public_detail" => {
                refuse(!(x334.is_string()), at335, "not string")?;
                refuse(chars_above(x334, 512), at335, "longer than 512 characters")?;
            }
            "retryable" => {
                refuse(!(x334.is_boolean()), at335, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x334.is_string()), at335, "not string")?;
                refuse(!fits(&RE_4, x334), at335, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at335.fail("unknown field");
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
                    | "not_capturable"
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
    for (k336, x337) in v.as_object().into_iter().flatten() {
        let at338 = &At::Key(at, k336);
        match k336.as_str() {
            "slot" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "state" => {
                check_operation_child_state(x337, at338)?;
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
            "node_operation_id" => {
                let matched = usize::from(check_operation_id(x337, at338).is_ok())
                    + usize::from(x337.is_null());
                refuse(
                    matched != 1,
                    at338,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "nodes" => {
                refuse(!(x337.is_array()), at338, "not array")?;
                refuse(items_above(x337, 8), at338, "more than 8 items")?;
                for (i, x339) in x337.as_array().into_iter().flatten().enumerate() {
                    let at340 = &At::Index(at338, i);
                    check_node_instance_key(x339, at340)?;
                }
            }
            "labels" => {
                refuse(!(x337.is_object()), at338, "not object")?;
                for (k341, x342) in x337.as_object().into_iter().flatten() {
                    let at343 = &At::Key(at338, k341);
                    refuse(!(x342.is_string()), at343, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x337, at338)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x337, at338)?;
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
            "archive_target" => {
                check_archive_target(x337, at338)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x337, at338)?;
            }
            _ => {
                return at338.fail("unknown field");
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
    for (k344, x345) in v.as_object().into_iter().flatten() {
        let at346 = &At::Key(at, k344);
        match k344.as_str() {
            "operation_id" => {
                check_operation_id(x345, at346)?;
            }
            "tenant_id" => {
                check_tenant_id(x345, at346)?;
            }
            "idempotency_key" => {
                refuse(!(x345.is_string()), at346, "not string")?;
            }
            "request_digest" => {
                check_manifest_digest(x345, at346)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x345, at346).is_ok())
                    + usize::from(x345.is_null());
                refuse(
                    matched != 1,
                    at346,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x345, at346)?;
            }
            "status" => {
                check_operation_status(x345, at346)?;
            }
            "phase" => {
                check_operation_phase(x345, at346)?;
            }
            "revision" => {
                refuse(!(is_integer(x345)), at346, "not integer")?;
                refuse(below(x345, 1), at346, "below 1")?;
            }
            "requested_completion" => {
                check_requested_completion(x345, at346)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x345, at346).is_ok())
                    + usize::from(x345.is_null());
                refuse(
                    matched != 1,
                    at346,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x345, at346).is_ok())
                    + usize::from(x345.is_null());
                refuse(
                    matched != 1,
                    at346,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x345, at346).is_ok())
                    + usize::from(x345.is_null());
                refuse(
                    matched != 1,
                    at346,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x345, at346).is_ok())
                    + usize::from(x345.is_null());
                refuse(
                    matched != 1,
                    at346,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x345.is_array()), at346, "not array")?;
                for (i, x347) in x345.as_array().into_iter().flatten().enumerate() {
                    let at348 = &At::Index(at346, i);
                    check_internal_operation_child(x347, at348)?;
                }
            }
            "result" => {
                refuse(
                    !(x345.is_object() || x345.is_null()),
                    at346,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x345, at346).is_ok())
                    + usize::from(x345.is_null());
                refuse(
                    matched != 1,
                    at346,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "deadline" => {
                refuse(
                    !(is_integer(x345) || x345.is_null()),
                    at346,
                    "not integer or null",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x345)), at346, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x345)), at346, "not integer")?;
            }
            _ => {
                return at346.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_kept_copy_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "needed"), at, "missing field needed")?;
    for (k349, x350) in v.as_object().into_iter().flatten() {
        let at351 = &At::Key(at, k349);
        match k349.as_str() {
            "needed" => {
                refuse(!(x350.is_boolean()), at351, "not boolean")?;
            }
            _ => {
                return at351.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_kept_copy_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    for (k352, x353) in v.as_object().into_iter().flatten() {
        let at354 = &At::Key(at, k352);
        match k352.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x353, at354)?;
            }
            "artifact_id" => {
                check_artifact_id(x353, at354)?;
            }
            _ => {
                return at354.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lifecycle_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k355, x356) in v.as_object().into_iter().flatten() {
        let at357 = &At::Key(at, k355);
        match k355.as_str() {
            "ttl_secs" => {
                refuse(
                    !(is_integer(x356) || x356.is_null()),
                    at357,
                    "not integer or null",
                )?;
                refuse(below(x356, 1), at357, "below 1")?;
                refuse(above(x356, 604800), at357, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x356, at357)?;
            }
            "auto_resume" => {
                refuse(!(x356.is_boolean()), at357, "not boolean")?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x356, at357)?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 0), at357, "below 0")?;
                refuse(above(x356, 604800), at357, "above 604800")?;
            }
            _ => {
                return at357.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lost_artifact(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    for (k358, x359) in v.as_object().into_iter().flatten() {
        let at360 = &At::Key(at, k358);
        match k358.as_str() {
            "artifact_id" => {
                check_artifact_id(x359, at360)?;
            }
            "tenant_id" => {
                check_tenant_id(x359, at360)?;
            }
            "objects" => {
                refuse(!(is_integer(x359)), at360, "not integer")?;
                refuse(below(x359, 1), at360, "below 1")?;
            }
            _ => {
                return at360.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lost_artifact_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifacts"), at, "missing field artifacts")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k361, x362) in v.as_object().into_iter().flatten() {
        let at363 = &At::Key(at, k361);
        match k361.as_str() {
            "artifacts" => {
                refuse(!(x362.is_array()), at363, "not array")?;
                for (i, x364) in x362.as_array().into_iter().flatten().enumerate() {
                    let at365 = &At::Index(at363, i);
                    check_lost_artifact(x364, at365)?;
                }
            }
            "next" => {
                let matched = usize::from(check_artifact_id(x362, at363).is_ok())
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

fn check_manifest_digest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_3, v), at, "does not match ^sha256:[0-9a-f]{64}$")?;
    Ok(())
}

fn check_mem_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "max_mib"), at, "missing field max_mib")?;
    for (k366, x367) in v.as_object().into_iter().flatten() {
        let at368 = &At::Key(at, k366);
        match k366.as_str() {
            "mode" => {
                check_mem_resize_mode(x367, at368)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x367)), at368, "not integer")?;
                refuse(below(x367, 1), at368, "below 1")?;
            }
            _ => {
                return at368.fail("unknown field");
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
    for (k369, x370) in v.as_object().into_iter().flatten() {
        let at371 = &At::Key(at, k369);
        match k369.as_str() {
            "document_digest" => {
                check_manifest_digest(x370, at371)?;
            }
            _ => {
                return at371.fail("unknown field");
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
    for (k372, x373) in v.as_object().into_iter().flatten() {
        let at374 = &At::Key(at, k372);
        match k372.as_str() {
            "code" => {
                refuse(!(x373.is_string()), at374, "not string")?;
                refuse(
                    !(matches!(x373.as_str(), Some("migration_failed"))),
                    at374,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                check_migration_reason(x373, at374)?;
            }
            "message" => {
                refuse(!(x373.is_string()), at374, "not string")?;
            }
            "retryable" => {
                refuse(!(x373.is_boolean()), at374, "not boolean")?;
            }
            _ => {
                return at374.fail("unknown field");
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
    for (k375, x376) in v.as_object().into_iter().flatten() {
        let at377 = &At::Key(at, k375);
        match k375.as_str() {
            "caller" => {
                check_node_instance_key(x376, at377)?;
            }
            "reason" => {
                check_migration_reason(x376, at377)?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x376, at377).is_ok())
                    + usize::from(x376.is_null());
                refuse(
                    matched != 1,
                    at377,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x376.is_string()), at377, "not string")?;
                refuse(
                    chars_above(x376, 4096),
                    at377,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at377.fail("unknown field");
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
    for (k378, x379) in v.as_object().into_iter().flatten() {
        let at380 = &At::Key(at, k378);
        match k378.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x379, at380)?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x379, at380).is_ok()) + usize::from(x379.is_null());
                refuse(
                    matched != 1,
                    at380,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x379, at380).is_ok()) + usize::from(x379.is_null());
                refuse(
                    matched != 1,
                    at380,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x379, at380)?;
            }
            _ => {
                return at380.fail("unknown field");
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
    for (k381, x382) in v.as_object().into_iter().flatten() {
        let at383 = &At::Key(at, k381);
        match k381.as_str() {
            "source_ms" => {
                let matched = usize::from(check_migration_stop_m1(x382, at383).is_ok())
                    + usize::from(x382.is_null());
                refuse(
                    matched != 1,
                    at383,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_migration_stop_m2(x382, at383).is_ok())
                    + usize::from(x382.is_null());
                refuse(
                    matched != 1,
                    at383,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at383.fail("unknown field");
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
    for (k384, x385) in v.as_object().into_iter().flatten() {
        let at386 = &At::Key(at, k384);
        match k384.as_str() {
            "migration_id" => {
                check_operation_id(x385, at386)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x385, at386)?;
            }
            "status" => {
                check_operation_status(x385, at386)?;
            }
            "step" => {
                let matched = usize::from(check_migration_step(x385, at386).is_ok())
                    + usize::from(x385.is_null());
                refuse(
                    matched != 1,
                    at386,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x385, at386).is_ok()) + usize::from(x385.is_null());
                refuse(
                    matched != 1,
                    at386,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x385, at386).is_ok()) + usize::from(x385.is_null());
                refuse(
                    matched != 1,
                    at386,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x385, at386).is_ok())
                    + usize::from(x385.is_null());
                refuse(
                    matched != 1,
                    at386,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_migration_error(x385, at386).is_ok())
                    + usize::from(x385.is_null());
                refuse(
                    matched != 1,
                    at386,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stop" => {
                let matched = usize::from(check_migration_stop(x385, at386).is_ok())
                    + usize::from(x385.is_null());
                refuse(
                    matched != 1,
                    at386,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "started_at" => {
                refuse(!(is_integer(x385)), at386, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x385)), at386, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x385)), at386, "not integer")?;
            }
            _ => {
                return at386.fail("unknown field");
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
    for (k387, x388) in v.as_object().into_iter().flatten() {
        let at389 = &At::Key(at, k387);
        match k387.as_str() {
            "run_id" => {
                refuse(!(x388.is_string()), at389, "not string")?;
                refuse(!fits(&RE_4, x388), at389, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x388.is_string()), at389, "not string")?;
                refuse(!fits(&RE_4, x388), at389, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x388)), at389, "not integer")?;
                refuse(below(x388, 1), at389, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x388)), at389, "not integer")?;
                refuse(below(x388, 1), at389, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x388)), at389, "not integer")?;
                refuse(below(x388, 1), at389, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x388)), at389, "not integer")?;
                refuse(below(x388, 1), at389, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x388)), at389, "not integer")?;
                refuse(below(x388, 1), at389, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x388, at389)?;
            }
            "active_digest" => {
                check_manifest_digest(x388, at389)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x388)), at389, "not integer")?;
            }
            "failure" => {
                refuse(!(x388.is_string()), at389, "not string")?;
                refuse(
                    chars_above(x388, 4096),
                    at389,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at389.fail("unknown field");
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
    for (k390, x391) in v.as_object().into_iter().flatten() {
        let at392 = &At::Key(at, k390);
        match k390.as_str() {
            "egress_connect_v4" => {
                refuse(!(x391.is_boolean()), at392, "not boolean")?;
            }
            "egress_connect_v6" => {
                refuse(!(x391.is_boolean()), at392, "not boolean")?;
            }
            "nat64" => {
                refuse(!(x391.is_boolean()), at392, "not boolean")?;
            }
            "native_guest_families" => {
                refuse(!(x391.is_array()), at392, "not array")?;
                refuse(!unique(x391), at392, "items repeat")?;
                for (i, x393) in x391.as_array().into_iter().flatten().enumerate() {
                    let at394 = &At::Index(at392, i);
                    refuse(!(x393.is_string()), at394, "not string")?;
                    refuse(
                        !(matches!(x393.as_str(), Some("ipv4" | "ipv6"))),
                        at394,
                        "not a value of the enumeration",
                    )?;
                }
            }
            "dns" => {
                refuse(!(x391.is_boolean()), at392, "not boolean")?;
            }
            "mtu" => {
                refuse(!(is_integer(x391)), at392, "not integer")?;
                refuse(below(x391, 576), at392, "below 576")?;
                refuse(above(x391, 65535), at392, "above 65535")?;
            }
            "probe_generation" => {
                refuse(!(is_integer(x391)), at392, "not integer")?;
                refuse(below(x391, 1), at392, "below 1")?;
            }
            "observed_at" => {
                refuse(!(is_integer(x391)), at392, "not integer")?;
            }
            "valid_until" => {
                refuse(!(is_integer(x391)), at392, "not integer")?;
            }
            _ => {
                return at392.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k395, x396) in v.as_object().into_iter().flatten() {
        let at397 = &At::Key(at, k395);
        match k395.as_str() {
            "servers" => {
                refuse(!(x396.is_array()), at397, "not array")?;
                refuse(items_below(x396, 1), at397, "fewer than 1 items")?;
                refuse(items_above(x396, 3), at397, "more than 3 items")?;
                refuse(!unique(x396), at397, "items repeat")?;
                for (i, x398) in x396.as_array().into_iter().flatten().enumerate() {
                    let at399 = &At::Index(at397, i);
                    check_network_dns_server(x398, at399)?;
                }
            }
            _ => {
                return at397.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k400, x401) in v.as_object().into_iter().flatten() {
        let at402 = &At::Key(at, k400);
        match k400.as_str() {
            "address" => {
                refuse(!(x401.is_string()), at402, "not string")?;
                refuse(chars_below(x401, 2), at402, "shorter than 2 characters")?;
                refuse(chars_above(x401, 45), at402, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x401)), at402, "not integer")?;
                refuse(below(x401, 1), at402, "below 1")?;
                refuse(above(x401, 65535), at402, "above 65535")?;
            }
            _ => {
                return at402.fail("unknown field");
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
    for (k403, x404) in v.as_object().into_iter().flatten() {
        let at405 = &At::Key(at, k403);
        match k403.as_str() {
            "egress_mode" => {
                check_egress_mode(x404, at405)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x404)), at405, "not integer")?;
                refuse(below(x404, 1), at405, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x404, at405)?;
            }
            "policy" => {
                check_network_policy_selection(x404, at405)?;
            }
            "dns" => {
                check_network_dns(x404, at405)?;
            }
            _ => {
                return at405.fail("unknown field");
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
    for (k406, x407) in v.as_object().into_iter().flatten() {
        let at408 = &At::Key(at, k406);
        match k406.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x407, at408)?;
            }
            "rules" => {
                refuse(!(x407.is_array()), at408, "not array")?;
                refuse(items_below(x407, 1), at408, "fewer than 1 items")?;
                refuse(items_above(x407, 1024), at408, "more than 1024 items")?;
                for (i, x409) in x407.as_array().into_iter().flatten().enumerate() {
                    let at410 = &At::Index(at408, i);
                    check_network_policy_rule(x409, at410)?;
                }
            }
            _ => {
                return at408.fail("unknown field");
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
    for (k411, x412) in v.as_object().into_iter().flatten() {
        let at413 = &At::Key(at, k411);
        match k411.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x412)), at413, "not integer")?;
                refuse(below(x412, 0), at413, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x412, at413)?;
            }
            "restrictions" => {
                refuse(!(x412.is_array()), at413, "not array")?;
                refuse(items_above(x412, 16), at413, "more than 16 items")?;
                refuse(!unique(x412), at413, "items repeat")?;
                for (i, x414) in x412.as_array().into_iter().flatten().enumerate() {
                    let at415 = &At::Index(at413, i);
                    check_network_policy_pin(x414, at415)?;
                }
            }
            "grants" => {
                refuse(!(x412.is_array()), at413, "not array")?;
                refuse(items_above(x412, 16), at413, "more than 16 items")?;
                refuse(!unique(x412), at413, "items repeat")?;
                for (i, x416) in x412.as_array().into_iter().flatten().enumerate() {
                    let at417 = &At::Index(at413, i);
                    check_network_policy_pin(x416, at417)?;
                }
            }
            "inline_digest" => {
                refuse(!(x412.is_string()), at413, "not string")?;
                refuse(
                    !fits(&RE_3, x412),
                    at413,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at413.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_content_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    for (k418, x419) in v.as_object().into_iter().flatten() {
        let at420 = &At::Key(at, k418);
        match k418.as_str() {
            "tenant_id" => {
                check_tenant_id(x419, at420)?;
            }
            "digest" => {
                check_manifest_digest(x419, at420)?;
            }
            _ => {
                return at420.fail("unknown field");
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
    for (k421, x422) in v.as_object().into_iter().flatten() {
        let at423 = &At::Key(at, k421);
        match k421.as_str() {
            "tenant_id" => {
                check_tenant_id(x422, at423)?;
            }
            "epoch" => {
                refuse(!(x422.is_string()), at423, "not string")?;
                refuse(!fits(&RE_4, x422), at423, "does not match ^[0-9a-f]{32}$")?;
            }
            "mode" => {
                check_network_policy_sync_mode(x422, at423)?;
            }
            "after" => {
                refuse(!(is_integer(x422)), at423, "not integer")?;
                refuse(below(x422, 0), at423, "below 0")?;
            }
            "watermark" => {
                refuse(!(is_integer(x422)), at423, "not integer")?;
                refuse(below(x422, 0), at423, "below 0")?;
            }
            _ => {
                return at423.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_document(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "allow"), at, "missing field allow")?;
    refuse(missing(v, "deny"), at, "missing field deny")?;
    for (k424, x425) in v.as_object().into_iter().flatten() {
        let at426 = &At::Key(at, k424);
        match k424.as_str() {
            "allow" => {
                check_network_policy_allow(x425, at426)?;
            }
            "deny" => {
                refuse(!(x425.is_array()), at426, "not array")?;
                refuse(items_above(x425, 1024), at426, "more than 1024 items")?;
                for (i, x427) in x425.as_array().into_iter().flatten().enumerate() {
                    let at428 = &At::Index(at426, i);
                    check_network_policy_rule(x427, at428)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x425, at426)?;
            }
            _ => {
                return at426.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_8, v),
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
    for (k429, x430) in v.as_object().into_iter().flatten() {
        let at431 = &At::Key(at, k429);
        match k429.as_str() {
            "tenant_id" => {
                check_tenant_id(x430, at431)?;
            }
            "reference" => {
                check_network_policy_reference(x430, at431)?;
            }
            "content_digest" => {
                refuse(!(x430.is_string()), at431, "not string")?;
                refuse(
                    !fits(&RE_3, x430),
                    at431,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "state" => {
                check_network_policy_version_state(x430, at431)?;
            }
            "revision" => {
                refuse(!(is_integer(x430)), at431, "not integer")?;
                refuse(below(x430, 1), at431, "below 1")?;
            }
            "catalog_epoch" => {
                refuse(!(x430.is_string()), at431, "not string")?;
                refuse(!fits(&RE_4, x430), at431, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at431.fail("unknown field");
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
    for (k432, x433) in v.as_object().into_iter().flatten() {
        let at434 = &At::Key(at, k432);
        match k432.as_str() {
            "reference" => {
                check_network_policy_reference(x433, at434)?;
            }
            "content_digest" => {
                refuse(!(x433.is_string()), at434, "not string")?;
                refuse(
                    !fits(&RE_3, x433),
                    at434,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at434.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_port_range(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "first"), at, "missing field first")?;
    refuse(missing(v, "last"), at, "missing field last")?;
    for (k435, x436) in v.as_object().into_iter().flatten() {
        let at437 = &At::Key(at, k435);
        match k435.as_str() {
            "first" => {
                refuse(!(is_integer(x436)), at437, "not integer")?;
                refuse(below(x436, 1), at437, "below 1")?;
                refuse(above(x436, 65535), at437, "above 65535")?;
            }
            "last" => {
                refuse(!(is_integer(x436)), at437, "not integer")?;
                refuse(below(x436, 1), at437, "below 1")?;
                refuse(above(x436, 65535), at437, "above 65535")?;
            }
            _ => {
                return at437.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "metadata"), at, "missing field metadata")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    for (k438, x439) in v.as_object().into_iter().flatten() {
        let at440 = &At::Key(at, k438);
        match k438.as_str() {
            "metadata" => {
                check_network_policy_metadata(x439, at440)?;
            }
            "document" => {
                check_network_policy_document(x439, at440)?;
            }
            _ => {
                return at440.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k441, x442) in v.as_object().into_iter().flatten() {
        let at443 = &At::Key(at, k441);
        match k441.as_str() {
            "policy_id" => {
                check_network_policy_id(x442, at443)?;
            }
            "version" => {
                check_network_policy_version(x442, at443)?;
            }
            _ => {
                return at443.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k444, x445) in v.as_object().into_iter().flatten() {
        let at446 = &At::Key(at, k444);
        match k444.as_str() {
            "domains" => {
                refuse(!(x445.is_array()), at446, "not array")?;
                refuse(items_below(x445, 1), at446, "fewer than 1 items")?;
                refuse(items_above(x445, 16384), at446, "more than 16384 items")?;
                for (i, x447) in x445.as_array().into_iter().flatten().enumerate() {
                    let at448 = &At::Index(at446, i);
                    refuse(!(x447.is_string()), at448, "not string")?;
                    refuse(chars_below(x447, 1), at448, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x447, 1024),
                        at448,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x445.is_array()), at446, "not array")?;
                refuse(items_below(x445, 1), at446, "fewer than 1 items")?;
                refuse(items_above(x445, 16384), at446, "more than 16384 items")?;
                for (i, x449) in x445.as_array().into_iter().flatten().enumerate() {
                    let at450 = &At::Index(at446, i);
                    refuse(!(x449.is_string()), at450, "not string")?;
                    refuse(chars_below(x449, 1), at450, "shorter than 1 characters")?;
                    refuse(chars_above(x449, 64), at450, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x445, at446)?;
            }
            "ports" => {
                refuse(!(x445.is_array()), at446, "not array")?;
                refuse(items_below(x445, 1), at446, "fewer than 1 items")?;
                refuse(items_above(x445, 1024), at446, "more than 1024 items")?;
                for (i, x451) in x445.as_array().into_iter().flatten().enumerate() {
                    let at452 = &At::Index(at446, i);
                    check_network_policy_port_range(x451, at452)?;
                }
            }
            _ => {
                return at446.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k453, x454) in v.as_object().into_iter().flatten() {
        let at455 = &At::Key(at, k453);
        match k453.as_str() {
            "restrictions" => {
                refuse(!(x454.is_array()), at455, "not array")?;
                refuse(items_above(x454, 16), at455, "more than 16 items")?;
                refuse(!unique(x454), at455, "items repeat")?;
                for (i, x456) in x454.as_array().into_iter().flatten().enumerate() {
                    let at457 = &At::Index(at455, i);
                    check_network_policy_reference(x456, at457)?;
                }
            }
            "grants" => {
                refuse(!(x454.is_array()), at455, "not array")?;
                refuse(items_above(x454, 16), at455, "more than 16 items")?;
                refuse(!unique(x454), at455, "items repeat")?;
                for (i, x458) in x454.as_array().into_iter().flatten().enumerate() {
                    let at459 = &At::Index(at455, i);
                    check_network_policy_reference(x458, at459)?;
                }
            }
            "inline" => {
                check_network_policy_document(x454, at455)?;
            }
            _ => {
                return at455.fail("unknown field");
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
    for (k460, x461) in v.as_object().into_iter().flatten() {
        let at462 = &At::Key(at, k460);
        match k460.as_str() {
            "tenant_id" => {
                check_tenant_id(x461, at462)?;
            }
            "cursor" => {
                check_network_policy_cursor(x461, at462)?;
            }
            "limit" => {
                refuse(!(is_integer(x461)), at462, "not integer")?;
                refuse(below(x461, 1), at462, "below 1")?;
                refuse(above(x461, 128), at462, "above 128")?;
            }
            "required" => {
                refuse(!(x461.is_array()), at462, "not array")?;
                refuse(items_above(x461, 16), at462, "more than 16 items")?;
                for (i, x463) in x461.as_array().into_iter().flatten().enumerate() {
                    let at464 = &At::Index(at462, i);
                    check_network_policy_reference(x463, at464)?;
                }
            }
            _ => {
                return at462.fail("unknown field");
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
    for (k465, x466) in v.as_object().into_iter().flatten() {
        let at467 = &At::Key(at, k465);
        match k465.as_str() {
            "cursor" => {
                check_network_policy_cursor(x466, at467)?;
            }
            "has_more" => {
                refuse(!(x466.is_boolean()), at467, "not boolean")?;
            }
            "reset" => {
                refuse(!(x466.is_boolean()), at467, "not boolean")?;
            }
            "changes" => {
                refuse(!(x466.is_array()), at467, "not array")?;
                refuse(items_above(x466, 128), at467, "more than 128 items")?;
                for (i, x468) in x466.as_array().into_iter().flatten().enumerate() {
                    let at469 = &At::Index(at467, i);
                    check_network_policy_metadata(x468, at469)?;
                }
            }
            "required" => {
                refuse(!(x466.is_array()), at467, "not array")?;
                refuse(items_above(x466, 16), at467, "more than 16 items")?;
                for (i, x470) in x466.as_array().into_iter().flatten().enumerate() {
                    let at471 = &At::Index(at467, i);
                    check_network_policy_record(x470, at471)?;
                }
            }
            _ => {
                return at467.fail("unknown field");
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
    for (k472, x473) in v.as_object().into_iter().flatten() {
        let at474 = &At::Key(at, k472);
        match k472.as_str() {
            "instance" => {
                check_node_instance_key(x473, at474)?;
            }
            "probe" => {
                check_node_probe(x473, at474)?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x473)), at474, "not integer")?;
            }
            "cell_id" => {
                refuse(!(x473.is_string()), at474, "not string")?;
            }
            "reap_fence" => {
                refuse(!(is_integer(x473)), at474, "not integer")?;
                refuse(below(x473, 1), at474, "below 1")?;
            }
            _ => {
                return at474.fail("unknown field");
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
    for (k475, x476) in v.as_object().into_iter().flatten() {
        let at477 = &At::Key(at, k475);
        match k475.as_str() {
            "migration_id" => {
                check_operation_id(x476, at477)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x476, at477)?;
            }
            "tenancy" => {
                check_tenancy(x476, at477)?;
            }
            "held" => {
                check_held_artifact_descriptor(x476, at477)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x476)), at477, "not integer")?;
                refuse(below(x476, 0), at477, "below 0")?;
            }
            _ => {
                return at477.fail("unknown field");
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
    for (k478, x479) in v.as_object().into_iter().flatten() {
        let at480 = &At::Key(at, k478);
        match k478.as_str() {
            "artifact_id" => {
                check_artifact_id(x479, at480)?;
            }
            "already_held" => {
                refuse(!(x479.is_boolean()), at480, "not boolean")?;
            }
            "objects" => {
                refuse(!(is_integer(x479)), at480, "not integer")?;
                refuse(below(x479, 0), at480, "below 0")?;
            }
            "bytes" => {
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

fn check_node_artifact_prefetch_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "memory_chain"), at, "missing field memory_chain")?;
    refuse(missing(v, "holders"), at, "missing field holders")?;
    refuse(missing(v, "deadline_at"), at, "missing field deadline_at")?;
    for (k481, x482) in v.as_object().into_iter().flatten() {
        let at483 = &At::Key(at, k481);
        match k481.as_str() {
            "migration_id" => {
                check_operation_id(x482, at483)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x482, at483)?;
            }
            "memory_chain" => {
                check_blob_digest(x482, at483)?;
            }
            "holders" => {
                refuse(!(x482.is_array()), at483, "not array")?;
                refuse(items_below(x482, 1), at483, "fewer than 1 items")?;
                refuse(items_above(x482, 16), at483, "more than 16 items")?;
                for (i, x484) in x482.as_array().into_iter().flatten().enumerate() {
                    let at485 = &At::Index(at483, i);
                    check_peer_holder(x484, at485)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x482)), at483, "not integer")?;
                refuse(below(x482, 0), at483, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x482, at483)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x482, at483)?;
            }
            _ => {
                return at483.fail("unknown field");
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
    for (k486, x487) in v.as_object().into_iter().flatten() {
        let at488 = &At::Key(at, k486);
        match k486.as_str() {
            "objects" => {
                refuse(!(is_integer(x487)), at488, "not integer")?;
                refuse(below(x487, 0), at488, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x487)), at488, "not integer")?;
                refuse(below(x487, 0), at488, "below 0")?;
            }
            "fetched_bytes" => {
                refuse(!(is_integer(x487)), at488, "not integer")?;
                refuse(below(x487, 0), at488, "below 0")?;
            }
            _ => {
                return at488.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    for (k489, x490) in v.as_object().into_iter().flatten() {
        let at491 = &At::Key(at, k489);
        match k489.as_str() {
            "tenant_id" => {
                check_tenant_id(x490, at491)?;
            }
            _ => {
                return at491.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "dropped"), at, "missing field dropped")?;
    for (k492, x493) in v.as_object().into_iter().flatten() {
        let at494 = &At::Key(at, k492);
        match k492.as_str() {
            "artifact_id" => {
                check_artifact_id(x493, at494)?;
            }
            "dropped" => {
                refuse(!(x493.is_boolean()), at494, "not boolean")?;
            }
            _ => {
                return at494.fail("unknown field");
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
    for (k495, x496) in v.as_object().into_iter().flatten() {
        let at497 = &At::Key(at, k495);
        match k495.as_str() {
            "kind" => {
                refuse(!(x496.is_string()), at497, "not string")?;
                refuse(
                    !(matches!(x496.as_str(), Some("boot_configured"))),
                    at497,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x496.is_string()), at497, "not string")?;
                refuse(chars_below(x496, 1), at497, "shorter than 1 characters")?;
                refuse(chars_above(x496, 256), at497, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x496, at497)?;
            }
            "mounts" => {
                refuse(!(x496.is_array()), at497, "not array")?;
                refuse(items_above(x496, 64), at497, "more than 64 items")?;
                for (i, x498) in x496.as_array().into_iter().flatten().enumerate() {
                    let at499 = &At::Index(at497, i);
                    check_node_mount_declaration(x498, at499)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x496, at497)?;
            }
            "toolkit_mounts" => {
                refuse(!(x496.is_array()), at497, "not array")?;
                refuse(items_above(x496, 8), at497, "more than 8 items")?;
                for (i, x500) in x496.as_array().into_iter().flatten().enumerate() {
                    let at501 = &At::Index(at497, i);
                    check_node_toolkit_mount(x500, at501)?;
                }
            }
            "export_path" => {
                refuse(!(x496.is_string()), at497, "not string")?;
                refuse(chars_below(x496, 2), at497, "shorter than 2 characters")?;
                refuse(
                    chars_above(x496, 4096),
                    at497,
                    "longer than 4096 characters",
                )?;
            }
            "warm" => {
                check_node_warm_spec(x496, at497)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x496)), at497, "not integer")?;
                refuse(below(x496, 1), at497, "below 1")?;
                refuse(above(x496, 32), at497, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x496, at497)?;
            }
            _ => {
                return at497.fail("unknown field");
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
    for (k502, x503) in v.as_object().into_iter().flatten() {
        let at504 = &At::Key(at, k502);
        match k502.as_str() {
            "agent_start_uptime_us" => {
                refuse(!(is_integer(x503)), at504, "not integer")?;
                refuse(below(x503, 0), at504, "below 0")?;
            }
            "ready_uptime_us" => {
                refuse(!(is_integer(x503)), at504, "not integer")?;
                refuse(below(x503, 0), at504, "below 0")?;
            }
            _ => {
                return at504.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_boot_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    for (k505, x506) in v.as_object().into_iter().flatten() {
        let at507 = &At::Key(at, k505);
        match k505.as_str() {
            "kind" => {
                refuse(!(x506.is_string()), at507, "not string")?;
                refuse(
                    !(matches!(x506.as_str(), Some("boot_registered"))),
                    at507,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x506, at507)?;
            }
            "application" => {
                check_template_start(x506, at507)?;
            }
            "mounts" => {
                refuse(!(x506.is_array()), at507, "not array")?;
                refuse(items_above(x506, 64), at507, "more than 64 items")?;
                for (i, x508) in x506.as_array().into_iter().flatten().enumerate() {
                    let at509 = &At::Index(at507, i);
                    check_node_mount_declaration(x508, at509)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x506, at507)?;
            }
            "toolkit_mounts" => {
                refuse(!(x506.is_array()), at507, "not array")?;
                refuse(items_above(x506, 8), at507, "more than 8 items")?;
                for (i, x510) in x506.as_array().into_iter().flatten().enumerate() {
                    let at511 = &At::Index(at507, i);
                    check_node_toolkit_mount(x510, at511)?;
                }
            }
            "export_path" => {
                refuse(!(x506.is_string()), at507, "not string")?;
                refuse(chars_below(x506, 2), at507, "shorter than 2 characters")?;
                refuse(
                    chars_above(x506, 4096),
                    at507,
                    "longer than 4096 characters",
                )?;
            }
            "mount_placeholders" => {
                refuse(!(x506.is_array()), at507, "not array")?;
                refuse(items_above(x506, 16), at507, "more than 16 items")?;
                for (i, x512) in x506.as_array().into_iter().flatten().enumerate() {
                    let at513 = &At::Index(at507, i);
                    refuse(!(x512.is_string()), at513, "not string")?;
                    refuse(chars_below(x512, 2), at513, "shorter than 2 characters")?;
                    refuse(
                        chars_above(x512, 4096),
                        at513,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "warm" => {
                check_node_warm_spec(x506, at507)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x506)), at507, "not integer")?;
                refuse(below(x506, 1), at507, "below 1")?;
                refuse(above(x506, 32), at507, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x506, at507)?;
            }
            _ => {
                return at507.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_cancel_create_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k514, x515) in v.as_object().into_iter().flatten() {
        let at516 = &At::Key(at, k514);
        match k514.as_str() {
            "outcome" => {
                check_node_cancel_create_outcome(x515, at516)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x515, at516).is_ok())
                    + usize::from(x515.is_null());
                refuse(
                    matched != 1,
                    at516,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at516.fail("unknown field");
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
    for (k517, x518) in v.as_object().into_iter().flatten() {
        let at519 = &At::Key(at, k517);
        match k517.as_str() {
            "instance_uid" => {
                refuse(!(x518.is_string()), at519, "not string")?;
                refuse(!fits(&RE_4, x518), at519, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at519.fail("unknown field");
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
    for (k520, x521) in v.as_object().into_iter().flatten() {
        let at522 = &At::Key(at, k520);
        match k520.as_str() {
            "snapshot" => {
                check_node_checkpoint_snapshot_state(x521, at522)?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x521, at522).is_ok())
                    + usize::from(x521.is_null());
                refuse(
                    matched != 1,
                    at522,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "parent" => {
                check_node_checkpoint_parent_state(x521, at522)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x521, at522).is_ok())
                    + usize::from(x521.is_null());
                refuse(
                    matched != 1,
                    at522,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                check_internal_error(x521, at522)?;
            }
            _ => {
                return at522.fail("unknown field");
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
    for (k523, x524) in v.as_object().into_iter().flatten() {
        let at525 = &At::Key(at, k523);
        match k523.as_str() {
            "restore_format" => {
                check_restore_format(x524, at525)?;
            }
            "cpu_template" => {
                refuse(!(x524.is_string()), at525, "not string")?;
                refuse(chars_below(x524, 1), at525, "shorter than 1 characters")?;
            }
            _ => {
                return at525.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    for (k526, x527) in v.as_object().into_iter().flatten() {
        let at528 = &At::Key(at, k526);
        match k526.as_str() {
            "mode" => {
                check_condemnation_mode(x527, at528)?;
            }
            "candidates" => {
                refuse(!(x527.is_array()), at528, "not array")?;
                refuse(items_above(x527, 50000), at528, "more than 50000 items")?;
                for (i, x529) in x527.as_array().into_iter().flatten().enumerate() {
                    let at530 = &At::Index(at528, i);
                    check_condemned_object(x529, at530)?;
                }
            }
            _ => {
                return at528.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation_ack(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "claimed"), at, "missing field claimed")?;
    for (k531, x532) in v.as_object().into_iter().flatten() {
        let at533 = &At::Key(at, k531);
        match k531.as_str() {
            "instance" => {
                check_node_instance_key(x532, at533)?;
            }
            "claimed" => {
                refuse(!(x532.is_array()), at533, "not array")?;
                refuse(!unique(x532), at533, "items repeat")?;
                for (i, x534) in x532.as_array().into_iter().flatten().enumerate() {
                    let at535 = &At::Index(at533, i);
                    check_origin_object_key(x534, at535)?;
                }
            }
            _ => {
                return at533.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "observed_at"), at, "missing field observed_at")?;
    for (k536, x537) in v.as_object().into_iter().flatten() {
        let at538 = &At::Key(at, k536);
        match k536.as_str() {
            "instance" => {
                check_node_instance_key(x537, at538)?;
            }
            "observed_at" => {
                refuse(!(is_integer(x537)), at538, "not integer")?;
            }
            _ => {
                return at538.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instances"), at, "missing field instances")?;
    for (k539, x540) in v.as_object().into_iter().flatten() {
        let at541 = &At::Key(at, k539);
        match k539.as_str() {
            "instances" => {
                refuse(!(x540.is_array()), at541, "not array")?;
                refuse(items_above(x540, 1024), at541, "more than 1024 items")?;
                for (i, x542) in x540.as_array().into_iter().flatten().enumerate() {
                    let at543 = &At::Index(at541, i);
                    check_node_instance_key(x542, at543)?;
                }
            }
            _ => {
                return at541.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "admitted"), at, "missing field admitted")?;
    refuse(
        missing(v, "last_contact_at"),
        at,
        "missing field last_contact_at",
    )?;
    for (k544, x545) in v.as_object().into_iter().flatten() {
        let at546 = &At::Key(at, k544);
        match k544.as_str() {
            "instance" => {
                check_node_instance_key(x545, at546)?;
            }
            "admitted" => {
                refuse(!(x545.is_boolean()), at546, "not boolean")?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x545)), at546, "not integer")?;
            }
            _ => {
                return at546.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_states(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "contacts"), at, "missing field contacts")?;
    for (k547, x548) in v.as_object().into_iter().flatten() {
        let at549 = &At::Key(at, k547);
        match k547.as_str() {
            "contacts" => {
                refuse(!(x548.is_array()), at549, "not array")?;
                for (i, x550) in x548.as_array().into_iter().flatten().enumerate() {
                    let at551 = &At::Index(at549, i);
                    check_node_contact_state(x550, at551)?;
                }
            }
            _ => {
                return at549.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contacts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cell_id"), at, "missing field cell_id")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "contacts"), at, "missing field contacts")?;
    for (k552, x553) in v.as_object().into_iter().flatten() {
        let at554 = &At::Key(at, k552);
        match k552.as_str() {
            "cell_id" => {
                refuse(!(x553.is_string()), at554, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x553)), at554, "not integer")?;
                refuse(below(x553, 1), at554, "below 1")?;
            }
            "contacts" => {
                refuse(!(x553.is_array()), at554, "not array")?;
                refuse(items_above(x553, 1024), at554, "more than 1024 items")?;
                for (i, x555) in x553.as_array().into_iter().flatten().enumerate() {
                    let at556 = &At::Index(at554, i);
                    check_node_contact(x555, at556)?;
                }
            }
            _ => {
                return at554.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contacts_recorded(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "not_admitted"), at, "missing field not_admitted")?;
    for (k557, x558) in v.as_object().into_iter().flatten() {
        let at559 = &At::Key(at, k557);
        match k557.as_str() {
            "not_admitted" => {
                refuse(!(x558.is_array()), at559, "not array")?;
                for (i, x560) in x558.as_array().into_iter().flatten().enumerate() {
                    let at561 = &At::Index(at559, i);
                    check_node_instance_key(x560, at561)?;
                }
            }
            _ => {
                return at559.fail("unknown field");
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
    for (k562, x563) in v.as_object().into_iter().flatten() {
        let at564 = &At::Key(at, k562);
        match k562.as_str() {
            "vendor" => {
                refuse(!(x563.is_string()), at564, "not string")?;
            }
            "family" => {
                refuse(!(x563.is_string()), at564, "not string")?;
            }
            "model" => {
                refuse(!(x563.is_string()), at564, "not string")?;
            }
            "meltdown" => {
                refuse(!(x563.is_string()), at564, "not string")?;
                refuse(chars_below(x563, 1), at564, "shorter than 1 characters")?;
            }
            "current_template" => {
                refuse(!(x563.is_string()), at564, "not string")?;
                refuse(chars_below(x563, 1), at564, "shorter than 1 characters")?;
            }
            "qualified_templates" => {
                refuse(!(x563.is_array()), at564, "not array")?;
                refuse(items_above(x563, 32), at564, "more than 32 items")?;
                refuse(!unique(x563), at564, "items repeat")?;
                for (i, x565) in x563.as_array().into_iter().flatten().enumerate() {
                    let at566 = &At::Index(at564, i);
                    refuse(!(x565.is_string()), at566, "not string")?;
                    refuse(chars_below(x565, 1), at566, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at564.fail("unknown field");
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
    for (k567, x568) in v.as_object().into_iter().flatten() {
        let at569 = &At::Key(at, k567);
        match k567.as_str() {
            "request_id" => {
                refuse(!(x568.is_string()), at569, "not string")?;
                refuse(!fits(&RE_4, x568), at569, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x568, at569)?;
            }
            "resources" => {
                check_resource_request(x568, at569)?;
            }
            "workload" => {
                check_node_workload(x568, at569)?;
            }
            "not_after" => {
                refuse(!(is_integer(x568)), at569, "not integer")?;
                refuse(below(x568, 0), at569, "below 0")?;
            }
            _ => {
                return at569.fail("unknown field");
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
    for (k570, x571) in v.as_object().into_iter().flatten() {
        let at572 = &At::Key(at, k570);
        match k570.as_str() {
            "outcome" => {
                check_node_create_outcome(x571, at572)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x571, at572).is_ok())
                    + usize::from(x571.is_null());
                refuse(
                    matched != 1,
                    at572,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x571, at572).is_ok())
                    + usize::from(x571.is_null());
                refuse(
                    matched != 1,
                    at572,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot" => {
                let matched = usize::from(check_node_boot_marks(x571, at572).is_ok())
                    + usize::from(x571.is_null());
                refuse(
                    matched != 1,
                    at572,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "timing" => {
                let matched = usize::from(check_node_create_timing(x571, at572).is_ok())
                    + usize::from(x571.is_null());
                refuse(
                    matched != 1,
                    at572,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "served_from" => {
                let matched = usize::from(check_served_from(x571, at572).is_ok())
                    + usize::from(x571.is_null());
                refuse(
                    matched != 1,
                    at572,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at572.fail("unknown field");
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
    for (k573, x574) in v.as_object().into_iter().flatten() {
        let at575 = &At::Key(at, k573);
        match k573.as_str() {
            "preflight_us" => {
                refuse(!(is_integer(x574)), at575, "not integer")?;
                refuse(below(x574, 0), at575, "below 0")?;
            }
            "creating_commit_us" => {
                refuse(!(is_integer(x574)), at575, "not integer")?;
                refuse(below(x574, 0), at575, "below 0")?;
            }
            "validate_us" => {
                refuse(!(is_integer(x574)), at575, "not integer")?;
                refuse(below(x574, 0), at575, "below 0")?;
            }
            "vm_start_us" => {
                refuse(!(is_integer(x574)), at575, "not integer")?;
                refuse(below(x574, 0), at575, "below 0")?;
            }
            "agent_connect_us" => {
                refuse(!(is_integer(x574)), at575, "not integer")?;
                refuse(below(x574, 0), at575, "below 0")?;
            }
            "agent_handshake_us" => {
                refuse(!(is_integer(x574)), at575, "not integer")?;
                refuse(below(x574, 0), at575, "below 0")?;
            }
            "fs_device_wait_us" => {
                refuse(!(is_integer(x574)), at575, "not integer")?;
                refuse(below(x574, 0), at575, "below 0")?;
            }
            "fs_mount_probe_us" => {
                refuse(!(is_integer(x574)), at575, "not integer")?;
                refuse(below(x574, 0), at575, "below 0")?;
            }
            "agent_ready_us" => {
                refuse(!(is_integer(x574)), at575, "not integer")?;
                refuse(below(x574, 0), at575, "below 0")?;
            }
            "running_commit_us" => {
                refuse(!(is_integer(x574)), at575, "not integer")?;
                refuse(below(x574, 0), at575, "below 0")?;
            }
            "total_us" => {
                refuse(!(is_integer(x574)), at575, "not integer")?;
                refuse(below(x574, 0), at575, "below 0")?;
            }
            _ => {
                return at575.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_discard_run_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k576, x577) in v.as_object().into_iter().flatten() {
        let at578 = &At::Key(at, k576);
        match k576.as_str() {
            "outcome" => {
                check_node_discard_run_outcome(x577, at578)?;
            }
            _ => {
                return at578.fail("unknown field");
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
    for (k579, x580) in v.as_object().into_iter().flatten() {
        let at581 = &At::Key(at, k579);
        match k579.as_str() {
            "instance_uid" => {
                refuse(!(x580.is_string()), at581, "not string")?;
                refuse(!fits(&RE_4, x580), at581, "does not match ^[0-9a-f]{32}$")?;
            }
            "tenancy" => {
                check_tenancy(x580, at581)?;
            }
            "execution_id" => {
                check_execution_id(x580, at581)?;
            }
            _ => {
                return at581.fail("unknown field");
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
    for (k582, x583) in v.as_object().into_iter().flatten() {
        let at584 = &At::Key(at, k582);
        match k582.as_str() {
            "egress_mode" => {
                check_egress_mode(x583, at584)?;
            }
            "policy_digest" => {
                refuse(!(x583.is_string()), at584, "not string")?;
                refuse(
                    !fits(&RE_3, x583),
                    at584,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "required_capabilities" => {
                refuse(!(x583.is_array()), at584, "not array")?;
                refuse(!unique(x583), at584, "items repeat")?;
                for (i, x585) in x583.as_array().into_iter().flatten().enumerate() {
                    let at586 = &At::Index(at584, i);
                    check_node_network_requirement(x585, at586)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x583)), at584, "not integer")?;
                refuse(below(x583, 1), at584, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x583, at584)?;
            }
            "policy" => {
                check_network_policy_binding(x583, at584)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x583)), at584, "not integer")?;
                refuse(below(x583, 1), at584, "below 1")?;
            }
            "dns" => {
                check_network_dns(x583, at584)?;
            }
            _ => {
                return at584.fail("unknown field");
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
    for (k587, x588) in v.as_object().into_iter().flatten() {
        let at589 = &At::Key(at, k587);
        match k587.as_str() {
            "toolkit" => {
                check_artifact_id(x588, at589)?;
            }
            "name" => {
                refuse(!(x588.is_string()), at589, "not string")?;
                refuse(
                    !fits(&RE_10, x588),
                    at589,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x588, at589)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x588)), at589, "not integer")?;
                refuse(below(x588, 1), at589, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x588)), at589, "not integer")?;
                refuse(below(x588, 0), at589, "below 0")?;
                refuse(above(x588, 23), at589, "above 23")?;
            }
            "copy" => {
                refuse(!(x588.is_string()), at589, "not string")?;
                refuse(!fits(&RE_4, x588), at589, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at589.fail("unknown field");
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
    for (k590, x591) in v.as_object().into_iter().flatten() {
        let at592 = &At::Key(at, k590);
        match k590.as_str() {
            "tenant_id" => {
                check_tenant_id(x591, at592)?;
            }
            "toolkit" => {
                check_artifact_id(x591, at592)?;
            }
            "name" => {
                refuse(!(x591.is_string()), at592, "not string")?;
                refuse(
                    !fits(&RE_10, x591),
                    at592,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x591, at592)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x591)), at592, "not integer")?;
                refuse(below(x591, 1), at592, "below 1")?;
            }
            "copy" => {
                refuse(!(x591.is_string()), at592, "not string")?;
                refuse(!fits(&RE_4, x591), at592, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at592.fail("unknown field");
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
    for (k593, x594) in v.as_object().into_iter().flatten() {
        let at595 = &At::Key(at, k593);
        match k593.as_str() {
            "mutation" => {
                check_node_mutation_request(x594, at595)?;
            }
            "artifact_id" => {
                check_artifact_id(x594, at595)?;
            }
            "fan_out" => {
                refuse(!(is_integer(x594)), at595, "not integer")?;
                refuse(below(x594, 0), at595, "below 0")?;
                refuse(above(x594, 16), at595, "above 16")?;
            }
            "child_plan_digest" => {
                check_manifest_digest(x594, at595)?;
            }
            "memory_compression" => {
                check_memory_compression(x594, at595)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x594)), at595, "not integer")?;
                refuse(below(x594, 100), at595, "below 100")?;
                refuse(above(x594, 600000), at595, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x594.is_boolean()), at595, "not boolean")?;
            }
            _ => {
                return at595.fail("unknown field");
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
    for (k596, x597) in v.as_object().into_iter().flatten() {
        let at598 = &At::Key(at, k596);
        match k596.as_str() {
            "network_policy_content" => {
                check_network_policy_document(x597, at598)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x597, at598)?;
            }
            "execution_id" => {
                check_execution_id(x597, at598)?;
            }
            "continuation" => {
                check_parent_continuation(x597, at598)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x597, at598)?;
            }
            _ => {
                return at598.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_heard_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    refuse(below(v, 0), at, "below 0")?;
    Ok(())
}

fn check_node_heard(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "silent_ms"), at, "missing field silent_ms")?;
    for (k599, x600) in v.as_object().into_iter().flatten() {
        let at601 = &At::Key(at, k599);
        match k599.as_str() {
            "instance" => {
                check_node_instance_key(x600, at601)?;
            }
            "silent_ms" => {
                let matched = usize::from(check_node_heard_m1(x600, at601).is_ok())
                    + usize::from(x600.is_null());
                refuse(
                    matched != 1,
                    at601,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at601.fail("unknown field");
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
        !fits(&RE_11, v),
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
    for (k602, x603) in v.as_object().into_iter().flatten() {
        let at604 = &At::Key(at, k602);
        match k602.as_str() {
            "migration_id" => {
                check_operation_id(x603, at604)?;
            }
            "template_ref" => {
                refuse(!(x603.is_string()), at604, "not string")?;
                refuse(chars_below(x603, 1), at604, "shorter than 1 characters")?;
                refuse(chars_above(x603, 256), at604, "longer than 256 characters")?;
            }
            "resources" => {
                check_resource_request(x603, at604)?;
            }
            "egress_mode" => {
                check_egress_mode(x603, at604)?;
            }
            "ceiling_secs" => {
                refuse(!(is_integer(x603)), at604, "not integer")?;
                refuse(below(x603, 1), at604, "below 1")?;
                refuse(above(x603, 86400), at604, "above 86400")?;
            }
            "mounts" => {
                refuse(!(x603.is_object()), at604, "not object")?;
                for (k605, x606) in x603.as_object().into_iter().flatten() {
                    let at607 = &At::Key(at604, k605);
                    refuse(!(is_integer(x606)), at607, "not integer")?;
                    refuse(below(x606, 1), at607, "below 1")?;
                }
            }
            "toolkit_images" => {
                refuse(!(x603.is_array()), at604, "not array")?;
                refuse(items_above(x603, 24), at604, "more than 24 items")?;
                for (i, x608) in x603.as_array().into_iter().flatten().enumerate() {
                    let at609 = &At::Index(at604, i);
                    check_pushed_toolkit(x608, at609)?;
                }
            }
            _ => {
                return at604.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_hold_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "held_before"), at, "missing field held_before")?;
    for (k610, x611) in v.as_object().into_iter().flatten() {
        let at612 = &At::Key(at, k610);
        match k610.as_str() {
            "migration_id" => {
                check_operation_id(x611, at612)?;
            }
            "held_before" => {
                refuse(!(x611.is_boolean()), at612, "not boolean")?;
            }
            _ => {
                return at612.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    for (k613, x614) in v.as_object().into_iter().flatten() {
        let at615 = &At::Key(at, k613);
        match k613.as_str() {
            "migration_id" => {
                check_operation_id(x614, at615)?;
            }
            _ => {
                return at615.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k616, x617) in v.as_object().into_iter().flatten() {
        let at618 = &At::Key(at, k616);
        match k616.as_str() {
            "released" => {
                refuse(!(x617.is_boolean()), at618, "not boolean")?;
            }
            _ => {
                return at618.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_instance_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    for (k619, x620) in v.as_object().into_iter().flatten() {
        let at621 = &At::Key(at, k619);
        match k619.as_str() {
            "node_id" => {
                check_node_id(x620, at621)?;
            }
            "instance_uid" => {
                check_instance_uid(x620, at621)?;
            }
            _ => {
                return at621.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "run"), at, "missing field run")?;
    for (k622, x623) in v.as_object().into_iter().flatten() {
        let at624 = &At::Key(at, k622);
        match k622.as_str() {
            "mutation" => {
                check_node_mutation_request(x623, at624)?;
            }
            "run" => {
                let matched = usize::from(check_node_run_fence(x623, at624).is_ok())
                    + usize::from(x623.is_null());
                refuse(
                    matched != 1,
                    at624,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at624.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k625, x626) in v.as_object().into_iter().flatten() {
        let at627 = &At::Key(at, k625);
        match k625.as_str() {
            "delivery" => {
                check_node_live_fs_delivery(x626, at627)?;
            }
            "capture" => {
                check_node_live_fs_capture(x626, at627)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x626)), at627, "not integer")?;
                refuse(below(x626, 1), at627, "below 1")?;
                refuse(above(x626, 600000), at627, "above 600000")?;
            }
            _ => {
                return at627.fail("unknown field");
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
    refuse(missing(v, "virt"), at, "missing field virt")?;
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
    for (k628, x629) in v.as_object().into_iter().flatten() {
        let at630 = &At::Key(at, k628);
        match k628.as_str() {
            "request_id" => {
                refuse(!(x629.is_string()), at630, "not string")?;
                refuse(!fits(&RE_4, x629), at630, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x629, at630)?;
            }
            "operation_id" => {
                check_operation_id(x629, at630)?;
            }
            "operation_digest" => {
                check_manifest_digest(x629, at630)?;
            }
            "slot" => {
                refuse(!(is_integer(x629)), at630, "not integer")?;
                refuse(below(x629, 0), at630, "below 0")?;
            }
            "sandbox_id" => {
                check_sandbox_id(x629, at630)?;
            }
            "tenant_id" => {
                check_tenant_id(x629, at630)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x629, at630)?;
            }
            "virt" => {
                check_tenant_virt(x629, at630)?;
            }
            "resources" => {
                check_resource_request(x629, at630)?;
            }
            "class" => {
                check_sandbox_class(x629, at630)?;
            }
            "limits" => {
                check_sandbox_limits(x629, at630)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x629, at630)?;
            }
            "network" => {
                check_node_network_input(x629, at630)?;
            }
            "labels" => {
                refuse(!(x629.is_object()), at630, "not object")?;
                for (k631, x632) in x629.as_object().into_iter().flatten() {
                    let at633 = &At::Key(at630, k631);
                    refuse(!(x632.is_string()), at633, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x629, at630)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x629, at630)?;
            }
            "archive_target" => {
                check_archive_target(x629, at630)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x629)), at630, "not integer")?;
                refuse(below(x629, 0), at630, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x629, at630)?;
            }
            _ => {
                return at630.fail("unknown field");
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
    for (k634, x635) in v.as_object().into_iter().flatten() {
        let at636 = &At::Key(at, k634);
        match k634.as_str() {
            "outcome" => {
                check_node_materialize_outcome(x635, at636)?;
            }
            "slot" => {
                refuse(!(is_integer(x635)), at636, "not integer")?;
                refuse(below(x635, 0), at636, "below 0")?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x635, at636).is_ok())
                    + usize::from(x635.is_null());
                refuse(
                    matched != 1,
                    at636,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x635, at636).is_ok())
                    + usize::from(x635.is_null());
                refuse(
                    matched != 1,
                    at636,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at636.fail("unknown field");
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
    for (k637, x638) in v.as_object().into_iter().flatten() {
        let at639 = &At::Key(at, k637);
        match k637.as_str() {
            "mode" => {
                check_node_mount_dax_mode(x638, at639)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x638)), at639, "not integer")?;
                refuse(below(x638, 2), at639, "below 2")?;
                refuse(above(x638, 1048576), at639, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x638.is_boolean()), at639, "not boolean")?;
            }
            _ => {
                return at639.fail("unknown field");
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
    for (k640, x641) in v.as_object().into_iter().flatten() {
        let at642 = &At::Key(at, k640);
        match k640.as_str() {
            "name" => {
                refuse(!(x641.is_string()), at642, "not string")?;
                refuse(chars_above(x641, 32), at642, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_12, x641),
                    at642,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x641.is_string()), at642, "not string")?;
                refuse(chars_below(x641, 2), at642, "shorter than 2 characters")?;
                refuse(
                    chars_above(x641, 4096),
                    at642,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_node_mount_source(x641, at642)?;
            }
            "snapshot_policy" => {
                check_node_mount_snapshot_policy(x641, at642)?;
            }
            "device_profile" => {
                check_node_mount_device_profile(x641, at642)?;
            }
            "cache" => {
                refuse(!(x641.is_boolean()), at642, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x641)), at642, "not integer")?;
                refuse(below(x641, 1), at642, "below 1")?;
                refuse(above(x641, 3600), at642, "above 3600")?;
            }
            "cache_lookups" => {
                check_node_mount_cache_lookups(x641, at642)?;
            }
            _ => {
                return at642.fail("unknown field");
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
    for (k643, x644) in v.as_object().into_iter().flatten() {
        let at645 = &At::Key(at, k643);
        match k643.as_str() {
            "dax" => {
                check_node_mount_dax(x644, at645)?;
            }
            "cache" => {
                check_node_mount_cache_preset(x644, at645)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x644)), at645, "not integer")?;
                refuse(below(x644, 1), at645, "below 1")?;
                refuse(above(x644, 64), at645, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x644)), at645, "not integer")?;
                refuse(below(x644, 1), at645, "below 1")?;
                refuse(above(x644, 32768), at645, "above 32768")?;
            }
            _ => {
                return at645.fail("unknown field");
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
    for (k646, x647) in v.as_object().into_iter().flatten() {
        let at648 = &At::Key(at, k646);
        match k646.as_str() {
            "kind" => {
                check_node_mount_source_kind(x647, at648)?;
            }
            "path" => {
                refuse(!(x647.is_string()), at648, "not string")?;
                refuse(chars_below(x647, 1), at648, "shorter than 1 characters")?;
                refuse(
                    chars_above(x647, 4096),
                    at648,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x647.is_string()), at648, "not string")?;
                refuse(chars_below(x647, 1), at648, "shorter than 1 characters")?;
                refuse(chars_above(x647, 107), at648, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x647.is_string()), at648, "not string")?;
                refuse(chars_below(x647, 1), at648, "shorter than 1 characters")?;
                refuse(chars_above(x647, 512), at648, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x647.is_string()), at648, "not string")?;
                refuse(chars_above(x647, 64), at648, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_13, x647),
                    at648,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x647.is_string()), at648, "not string")?;
                refuse(chars_below(x647, 1), at648, "shorter than 1 characters")?;
                refuse(chars_above(x647, 256), at648, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x647.is_object()), at648, "not object")?;
                for (k649, x650) in x647.as_object().into_iter().flatten() {
                    let at651 = &At::Key(at648, k649);
                    refuse(!(x650.is_string()), at651, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x647)), at648, "not integer")?;
                refuse(below(x647, 1), at648, "below 1")?;
            }
            "fs" => {
                check_node_mount_ephemeral_fs(x647, at648)?;
            }
            "owner" => {
                refuse(!(x647.is_string()), at648, "not string")?;
                refuse(
                    !fits(&RE_14, x647),
                    at648,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x647)), at648, "not integer")?;
                refuse(below(x647, 0), at648, "below 0")?;
                refuse(above(x647, 4095), at648, "above 4095")?;
            }
            "access" => {
                check_node_mount_access(x647, at648)?;
            }
            "subpath" => {
                refuse(!(x647.is_string()), at648, "not string")?;
                refuse(chars_below(x647, 1), at648, "shorter than 1 characters")?;
                refuse(chars_above(x647, 512), at648, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x647.is_string()), at648, "not string")?;
                refuse(
                    !fits(&RE_9, x647),
                    at648,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at648.fail("unknown field");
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
    for (k652, x653) in v.as_object().into_iter().flatten() {
        let at654 = &At::Key(at, k652);
        match k652.as_str() {
            "request_id" => {
                refuse(!(x653.is_string()), at654, "not string")?;
                refuse(!fits(&RE_4, x653), at654, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x653, at654)?;
            }
            "operation_digest" => {
                check_manifest_digest(x653, at654)?;
            }
            "tenant_id" => {
                check_tenant_id(x653, at654)?;
            }
            _ => {
                return at654.fail("unknown field");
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
    for (k655, x656) in v.as_object().into_iter().flatten() {
        let at657 = &At::Key(at, k655);
        match k655.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x656)), at657, "not integer")?;
                refuse(below(x656, 0), at657, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x656, at657)?;
            }
            _ => {
                return at657.fail("unknown field");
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
    for (k658, x659) in v.as_object().into_iter().flatten() {
        let at660 = &At::Key(at, k658);
        match k658.as_str() {
            "egress_mode" => {
                check_egress_mode(x659, at660)?;
            }
            "required_capabilities" => {
                refuse(!(x659.is_array()), at660, "not array")?;
                refuse(!unique(x659), at660, "items repeat")?;
                for (i, x661) in x659.as_array().into_iter().flatten().enumerate() {
                    let at662 = &At::Index(at660, i);
                    check_node_network_requirement(x661, at662)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x659)), at660, "not integer")?;
                refuse(below(x659, 1), at660, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x659, at660)?;
            }
            "policy" => {
                check_network_policy_binding(x659, at660)?;
            }
            "inline" => {
                check_network_policy_document(x659, at660)?;
            }
            "dns" => {
                check_network_dns(x659, at660)?;
            }
            _ => {
                return at660.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_policy_prepare_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k663, x664) in v.as_object().into_iter().flatten() {
        let at665 = &At::Key(at, k663);
        match k663.as_str() {
            "tenant_id" => {
                check_tenant_id(x664, at665)?;
            }
            "required" => {
                refuse(!(x664.is_array()), at665, "not array")?;
                refuse(items_above(x664, 16), at665, "more than 16 items")?;
                refuse(!unique(x664), at665, "items repeat")?;
                for (i, x666) in x664.as_array().into_iter().flatten().enumerate() {
                    let at667 = &At::Index(at665, i);
                    check_network_policy_reference(x666, at667)?;
                }
            }
            _ => {
                return at665.fail("unknown field");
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
    for (k668, x669) in v.as_object().into_iter().flatten() {
        let at670 = &At::Key(at, k668);
        match k668.as_str() {
            "catalog" => {
                check_network_policy_sync_response(x669, at670)?;
            }
            "mandatory_epoch" => {
                refuse(!(is_integer(x669)), at670, "not integer")?;
                refuse(below(x669, 0), at670, "below 0")?;
            }
            "revoked" => {
                refuse(!(x669.is_boolean()), at670, "not boolean")?;
            }
            "ceiling" => {
                check_network_policy_pin(x669, at670)?;
            }
            _ => {
                return at670.fail("unknown field");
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
    for (k671, x672) in v.as_object().into_iter().flatten() {
        let at673 = &At::Key(at, k671);
        match k671.as_str() {
            "notice_id" => {
                refuse(!(is_integer(x672)), at673, "not integer")?;
                refuse(below(x672, 1), at673, "below 1")?;
            }
            "notice" => {
                check_node_notice_request(x672, at673)?;
            }
            "created_at" => {
                refuse(!(is_integer(x672)), at673, "not integer")?;
            }
            _ => {
                return at673.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notices"), at, "missing field notices")?;
    for (k674, x675) in v.as_object().into_iter().flatten() {
        let at676 = &At::Key(at, k674);
        match k674.as_str() {
            "notices" => {
                refuse(!(x675.is_array()), at676, "not array")?;
                refuse(items_below(x675, 1), at676, "fewer than 1 items")?;
                refuse(items_above(x675, 1024), at676, "more than 1024 items")?;
                for (i, x677) in x675.as_array().into_iter().flatten().enumerate() {
                    let at678 = &At::Index(at676, i);
                    check_node_notice_request(x677, at678)?;
                }
            }
            _ => {
                return at676.fail("unknown field");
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
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k679, x680) in v.as_object().into_iter().flatten() {
        let at681 = &At::Key(at, k679);
        match k679.as_str() {
            "notices" => {
                refuse(!(x680.is_array()), at681, "not array")?;
                for (i, x682) in x680.as_array().into_iter().flatten().enumerate() {
                    let at683 = &At::Index(at681, i);
                    check_node_notice(x682, at683)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x680) || x680.is_null()),
                    at681,
                    "not integer or null",
                )?;
                refuse(below(x680, 0), at681, "below 0")?;
            }
            _ => {
                return at681.fail("unknown field");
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
    for (k684, x685) in v.as_object().into_iter().flatten() {
        let at686 = &At::Key(at, k684);
        match k684.as_str() {
            "kind" => {
                check_node_notice_kind(x685, at686)?;
            }
            "subject" => {
                refuse(!(x685.is_string()), at686, "not string")?;
                refuse(chars_below(x685, 1), at686, "shorter than 1 characters")?;
                refuse(chars_above(x685, 128), at686, "longer than 128 characters")?;
            }
            "node_id" => {
                check_node_id(x685, at686)?;
            }
            "instance_uid" => {
                let matched = usize::from(check_node_notice_request_m1(x685, at686).is_ok())
                    + usize::from(x685.is_null());
                refuse(
                    matched != 1,
                    at686,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x685, at686)?;
            }
            _ => {
                return at686.fail("unknown field");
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
    for (k687, x688) in v.as_object().into_iter().flatten() {
        let at689 = &At::Key(at, k687);
        match k687.as_str() {
            "name" => {
                check_node_image_digest(x688, at689)?;
            }
            "copy" => {
                check_copy_id(x688, at689)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x688)), at689, "not integer")?;
                refuse(below(x688, 1), at689, "below 1")?;
            }
            _ => {
                return at689.fail("unknown field");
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
    for (k690, x691) in v.as_object().into_iter().flatten() {
        let at692 = &At::Key(at, k690);
        match k690.as_str() {
            "origin" => {
                check_origin_id(x691, at692)?;
            }
            "objects" => {
                refuse(!(x691.is_array()), at692, "not array")?;
                refuse(items_below(x691, 1), at692, "fewer than 1 items")?;
                refuse(items_above(x691, 64), at692, "more than 64 items")?;
                for (i, x693) in x691.as_array().into_iter().flatten().enumerate() {
                    let at694 = &At::Index(at692, i);
                    check_node_object_copy(x693, at694)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x691)), at692, "not integer")?;
            }
            _ => {
                return at692.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_objects_verified(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "verified"), at, "missing field verified")?;
    for (k695, x696) in v.as_object().into_iter().flatten() {
        let at697 = &At::Key(at, k695);
        match k695.as_str() {
            "verified" => {
                refuse(!(x696.is_array()), at697, "not array")?;
                refuse(items_above(x696, 64), at697, "more than 64 items")?;
                for (i, x698) in x696.as_array().into_iter().flatten().enumerate() {
                    let at699 = &At::Index(at697, i);
                    check_node_image_digest(x698, at699)?;
                }
            }
            _ => {
                return at697.fail("unknown field");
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
    for (k700, x701) in v.as_object().into_iter().flatten() {
        let at702 = &At::Key(at, k700);
        match k700.as_str() {
            "operation_id" => {
                check_operation_id(x701, at702)?;
            }
            "disposition_url" => {
                refuse(!(x701.is_string()), at702, "not string")?;
            }
            "current_phase" => {
                check_node_operation_phase(x701, at702)?;
            }
            _ => {
                return at702.fail("unknown field");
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
    for (k703, x704) in v.as_object().into_iter().flatten() {
        let at705 = &At::Key(at, k703);
        match k703.as_str() {
            "operation_id" => {
                check_operation_id(x704, at705)?;
            }
            "disposition" => {
                check_disposition(x704, at705)?;
            }
            "phase" => {
                check_node_operation_phase(x704, at705)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x704, at705).is_ok())
                    + usize::from(x704.is_null());
                refuse(
                    matched != 1,
                    at705,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x704, at705).is_ok())
                    + usize::from(x704.is_null());
                refuse(
                    matched != 1,
                    at705,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "pause_sealed" => {
                let matched = usize::from(check_node_pause_sealed(x704, at705).is_ok())
                    + usize::from(x704.is_null());
                refuse(
                    matched != 1,
                    at705,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_sealed" => {
                let matched = usize::from(check_node_fork_source_sealed(x704, at705).is_ok())
                    + usize::from(x704.is_null());
                refuse(
                    matched != 1,
                    at705,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_failure" => {
                let matched = usize::from(check_node_checkpoint_failure(x704, at705).is_ok())
                    + usize::from(x704.is_null());
                refuse(
                    matched != 1,
                    at705,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x704, at705).is_ok())
                    + usize::from(x704.is_null());
                refuse(
                    matched != 1,
                    at705,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "updated_at" => {
                refuse(!(is_integer(x704)), at705, "not integer")?;
            }
            "template_published" => {
                let matched = usize::from(check_node_template_published(x704, at705).is_ok())
                    + usize::from(x704.is_null());
                refuse(
                    matched != 1,
                    at705,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at705.fail("unknown field");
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
    for (k706, x707) in v.as_object().into_iter().flatten() {
        let at708 = &At::Key(at, k706);
        match k706.as_str() {
            "mutation" => {
                check_node_mutation_request(x707, at708)?;
            }
            "kind" => {
                check_pause_kind(x707, at708)?;
            }
            "retention" => {
                check_pause_retention(x707, at708)?;
            }
            "reuse" => {
                check_snapshot_reuse(x707, at708)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x707)), at708, "not integer")?;
                refuse(below(x707, 1), at708, "below 1")?;
            }
            "archive_target" => {
                check_archive_target(x707, at708)?;
            }
            "memory_compression" => {
                check_memory_compression(x707, at708)?;
            }
            "handoff" => {
                check_handoff_plan(x707, at708)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x707)), at708, "not integer")?;
                refuse(below(x707, 100), at708, "below 100")?;
                refuse(above(x707, 600000), at708, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x707.is_boolean()), at708, "not boolean")?;
            }
            _ => {
                return at708.fail("unknown field");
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
    for (k709, x710) in v.as_object().into_iter().flatten() {
        let at711 = &At::Key(at, k709);
        match k709.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x710, at711)?;
            }
            "source_execution_id" => {
                check_execution_id(x710, at711)?;
            }
            "tenancy" => {
                check_tenancy(x710, at711)?;
            }
            "state" => {
                refuse(!(x710.is_string()), at711, "not string")?;
                refuse(
                    !(matches!(x710.as_str(), Some("paused_local_ready"))),
                    at711,
                    "not a value of the enumeration",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x710, at711)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x710, at711)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x710)), at711, "not integer")?;
            }
            _ => {
                return at711.fail("unknown field");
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
    for (k712, x713) in v.as_object().into_iter().flatten() {
        let at714 = &At::Key(at, k712);
        match k712.as_str() {
            "endpoint_id" => {
                refuse(!(x713.is_string()), at714, "not string")?;
                refuse(!fits(&RE_1, x713), at714, "does not match ^[0-9a-f]{64}$")?;
            }
            "direct_addresses" => {
                refuse(!(x713.is_array()), at714, "not array")?;
                refuse(items_above(x713, 32), at714, "more than 32 items")?;
                for (i, x715) in x713.as_array().into_iter().flatten().enumerate() {
                    let at716 = &At::Index(at714, i);
                    refuse(!(x715.is_string()), at716, "not string")?;
                    refuse(chars_below(x715, 1), at716, "shorter than 1 characters")?;
                    refuse(chars_above(x715, 256), at716, "longer than 256 characters")?;
                }
            }
            _ => {
                return at714.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probed_at"), at, "missing field probed_at")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k717, x718) in v.as_object().into_iter().flatten() {
        let at719 = &At::Key(at, k717);
        match k717.as_str() {
            "probed_at" => {
                refuse(!(is_integer(x718)), at719, "not integer")?;
            }
            "outcome" => {
                refuse(!(x718.is_string()), at719, "not string")?;
                refuse(
                    !(matches!(x718.as_str(), Some("unreachable"))),
                    at719,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at719.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k720, x721) in v.as_object().into_iter().flatten() {
        let at722 = &At::Key(at, k720);
        match k720.as_str() {
            "class" => {
                check_node_publication_failure_class(x721, at722)?;
            }
            "reason" => {
                refuse(!(x721.is_string()), at722, "not string")?;
            }
            _ => {
                return at722.fail("unknown field");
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
    for (k723, x724) in v.as_object().into_iter().flatten() {
        let at725 = &At::Key(at, k723);
        match k723.as_str() {
            "operation_id" => {
                check_operation_id(x724, at725)?;
            }
            "fence" => {
                refuse(!(is_integer(x724)), at725, "not integer")?;
                refuse(below(x724, 0), at725, "below 0")?;
            }
            "stale" => {
                refuse(!(x724.is_array()), at725, "not array")?;
                refuse(items_above(x724, 4096), at725, "more than 4096 items")?;
                for (i, x726) in x724.as_array().into_iter().flatten().enumerate() {
                    let at727 = &At::Index(at725, i);
                    check_origin_object_name(x726, at727)?;
                }
            }
            "ready" => {
                refuse(!(x724.is_boolean()), at725, "not boolean")?;
            }
            _ => {
                return at725.fail("unknown field");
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
    for (k728, x729) in v.as_object().into_iter().flatten() {
        let at730 = &At::Key(at, k728);
        match k728.as_str() {
            "artifact_id" => {
                check_artifact_id(x729, at730)?;
            }
            "operation_id" => {
                check_operation_id(x729, at730)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x729, at730).is_ok())
                    + usize::from(x729.is_null());
                refuse(
                    matched != 1,
                    at730,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x729, at730).is_ok())
                    + usize::from(x729.is_null());
                refuse(
                    matched != 1,
                    at730,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fence" => {
                refuse(!(is_integer(x729)), at730, "not integer")?;
                refuse(below(x729, 0), at730, "below 0")?;
            }
            "phase" => {
                check_node_publication_phase(x729, at730)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x729) || x729.is_null()),
                    at730,
                    "not integer or null",
                )?;
                refuse(below(x729, 1), at730, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x729) || x729.is_null()),
                    at730,
                    "not integer or null",
                )?;
                refuse(below(x729, 1), at730, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x729) || x729.is_null()),
                    at730,
                    "not integer or null",
                )?;
                refuse(below(x729, 1), at730, "below 1")?;
            }
            "durable_location" => {
                refuse(
                    !(x729.is_string() || x729.is_null()),
                    at730,
                    "not string or null",
                )?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x729, at730).is_ok())
                    + usize::from(x729.is_null());
                refuse(
                    matched != 1,
                    at730,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x729, at730).is_ok())
                    + usize::from(x729.is_null());
                refuse(
                    matched != 1,
                    at730,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x729.is_array()), at730, "not array")?;
                refuse(items_above(x729, 4096), at730, "more than 4096 items")?;
                for (i, x731) in x729.as_array().into_iter().flatten().enumerate() {
                    let at732 = &At::Index(at730, i);
                    check_object_copy_ref(x731, at732)?;
                }
            }
            "object_digests" => {
                refuse(!(x729.is_array()), at730, "not array")?;
                refuse(!unique(x729), at730, "items repeat")?;
                for (i, x733) in x729.as_array().into_iter().flatten().enumerate() {
                    let at734 = &At::Index(at730, i);
                    check_origin_object_name(x733, at734)?;
                }
            }
            "object_count" => {
                refuse(
                    !(is_integer(x729) || x729.is_null()),
                    at730,
                    "not integer or null",
                )?;
                refuse(below(x729, 1), at730, "below 1")?;
            }
            "failure" => {
                let matched = usize::from(check_node_publication_failure(x729, at730).is_ok())
                    + usize::from(x729.is_null());
                refuse(
                    matched != 1,
                    at730,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holder" => {
                check_peer_holder(x729, at730)?;
            }
            _ => {
                return at730.fail("unknown field");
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
    for (k735, x736) in v.as_object().into_iter().flatten() {
        let at737 = &At::Key(at, k735);
        match k735.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x736, at737)?;
            }
            "version_artifact_id" => {
                check_artifact_id(x736, at737)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x736, at737)?;
            }
            "start" => {
                check_template_start(x736, at737)?;
            }
            "memory_compression" => {
                check_memory_compression(x736, at737)?;
            }
            "tools" => {
                check_template_tools(x736, at737)?;
            }
            _ => {
                return at737.fail("unknown field");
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
    for (k738, x739) in v.as_object().into_iter().flatten() {
        let at740 = &At::Key(at, k738);
        match k738.as_str() {
            "instance" => {
                check_node_instance_key(x739, at740)?;
            }
            "node_tag" => {
                check_node_tag(x739, at740)?;
            }
            "control_address" => {
                refuse(!(x739.is_string()), at740, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x739.is_string()), at740, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_record_m1(x739, at740).is_ok())
                    + usize::from(x739.is_null());
                refuse(
                    matched != 1,
                    at740,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "admitted" => {
                refuse(!(x739.is_boolean()), at740, "not boolean")?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x739)), at740, "not integer")?;
                refuse(below(x739, 1), at740, "below 1")?;
                refuse(above(x739, 300), at740, "above 300")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x739)), at740, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x739, at740)?;
            }
            "capabilities" => {
                refuse(!(x739.is_array()), at740, "not array")?;
                refuse(!unique(x739), at740, "items repeat")?;
                for (i, x741) in x739.as_array().into_iter().flatten().enumerate() {
                    let at742 = &At::Index(at740, i);
                    refuse(!(x741.is_string()), at742, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x739, at740)?;
            }
            "network" => {
                check_network_capability(x739, at740)?;
            }
            "cpu" => {
                check_node_cpu_label(x739, at740)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x739, at740).is_ok())
                    + usize::from(x739.is_null());
                refuse(
                    matched != 1,
                    at740,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x739, at740)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x739, at740)?;
            }
            "peer" => {
                check_node_peer_endpoint(x739, at740)?;
            }
            _ => {
                return at740.fail("unknown field");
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
    for (k743, x744) in v.as_object().into_iter().flatten() {
        let at745 = &At::Key(at, k743);
        match k743.as_str() {
            "view_epoch" => {
                refuse(!(is_integer(x744)), at745, "not integer")?;
                refuse(below(x744, 0), at745, "below 0")?;
            }
            "condemnations" => {
                refuse(!(x744.is_array()), at745, "not array")?;
                for (i, x746) in x744.as_array().into_iter().flatten().enumerate() {
                    let at747 = &At::Index(at745, i);
                    check_condemnation(x746, at747)?;
                }
            }
            _ => {
                return at745.fail("unknown field");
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
    for (k748, x749) in v.as_object().into_iter().flatten() {
        let at750 = &At::Key(at, k748);
        match k748.as_str() {
            "instance" => {
                check_node_instance_key(x749, at750)?;
            }
            "node_tag" => {
                check_node_tag(x749, at750)?;
            }
            "control_address" => {
                refuse(!(x749.is_string()), at750, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x749.is_string()), at750, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_registration_request_m1(x749, at750).is_ok())
                    + usize::from(x749.is_null());
                refuse(
                    matched != 1,
                    at750,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x749)), at750, "not integer")?;
                refuse(below(x749, 1), at750, "below 1")?;
                refuse(above(x749, 300), at750, "above 300")?;
            }
            "sent_at" => {
                refuse(!(is_integer(x749)), at750, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x749, at750)?;
            }
            "capabilities" => {
                refuse(!(x749.is_array()), at750, "not array")?;
                refuse(!unique(x749), at750, "items repeat")?;
                for (i, x751) in x749.as_array().into_iter().flatten().enumerate() {
                    let at752 = &At::Index(at750, i);
                    refuse(!(x751.is_string()), at752, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x749, at750)?;
            }
            "network" => {
                check_network_capability(x749, at750)?;
            }
            "cpu" => {
                check_node_cpu_label(x749, at750)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x749, at750).is_ok())
                    + usize::from(x749.is_null());
                refuse(
                    matched != 1,
                    at750,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x749, at750)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x749, at750)?;
            }
            "peer" => {
                check_node_peer_endpoint(x749, at750)?;
            }
            _ => {
                return at750.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_registry_snapshot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "epoch"), at, "missing field epoch")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k753, x754) in v.as_object().into_iter().flatten() {
        let at755 = &At::Key(at, k753);
        match k753.as_str() {
            "epoch" => {
                check_feed_epoch(x754, at755)?;
            }
            "revision" => {
                refuse(!(is_integer(x754)), at755, "not integer")?;
                refuse(below(x754, 0), at755, "below 0")?;
            }
            "nodes" => {
                refuse(!(x754.is_array()), at755, "not array")?;
                for (i, x756) in x754.as_array().into_iter().flatten().enumerate() {
                    let at757 = &At::Index(at755, i);
                    check_node_record(x756, at757)?;
                }
            }
            _ => {
                return at755.fail("unknown field");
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
    for (k758, x759) in v.as_object().into_iter().flatten() {
        let at760 = &At::Key(at, k758);
        match k758.as_str() {
            "mutation" => {
                check_node_mutation_request(x759, at760)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x759)), at760, "not integer")?;
                refuse(below(x759, 1), at760, "below 1")?;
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

fn check_node_resource_amounts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k761, x762) in v.as_object().into_iter().flatten() {
        let at763 = &At::Key(at, k761);
        refuse(!(is_integer(x762)), at763, "not integer")?;
        refuse(below(x762, 0), at763, "below 0")?;
    }
    Ok(())
}

fn check_node_resource_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "descriptors"), at, "missing field descriptors")?;
    for (k764, x765) in v.as_object().into_iter().flatten() {
        let at766 = &At::Key(at, k764);
        match k764.as_str() {
            "revision" => {
                refuse(!(is_integer(x765)), at766, "not integer")?;
                refuse(below(x765, 1), at766, "below 1")?;
            }
            "descriptors" => {
                refuse(!(x765.is_array()), at766, "not array")?;
                for (i, x767) in x765.as_array().into_iter().flatten().enumerate() {
                    let at768 = &At::Index(at766, i);
                    refuse(!(x767.is_string()), at768, "not string")?;
                }
            }
            _ => {
                return at766.fail("unknown field");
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
    for (k769, x770) in v.as_object().into_iter().flatten() {
        let at771 = &At::Key(at, k769);
        match k769.as_str() {
            "mutation" => {
                check_node_mutation_request(x770, at771)?;
            }
            "expected_instance" => {
                check_node_instance_key(x770, at771)?;
            }
            "run" => {
                check_node_run_fence(x770, at771)?;
            }
            "restart" => {
                check_restart_application_request(x770, at771)?;
            }
            _ => {
                return at771.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_attempt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k772, x773) in v.as_object().into_iter().flatten() {
        let at774 = &At::Key(at, k772);
        match k772.as_str() {
            "tenancy" => {
                check_tenancy(x773, at774)?;
            }
            "operation_id" => {
                check_operation_id(x773, at774)?;
            }
            _ => {
                return at774.fail("unknown field");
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
    for (k775, x776) in v.as_object().into_iter().flatten() {
        let at777 = &At::Key(at, k775);
        match k775.as_str() {
            "tenancy" => {
                check_tenancy(x776, at777)?;
            }
            "operation_id" => {
                check_operation_id(x776, at777)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x776)), at777, "not integer")?;
            }
            _ => {
                return at777.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k778, x779) in v.as_object().into_iter().flatten() {
        let at780 = &At::Key(at, k778);
        match k778.as_str() {
            "outcome" => {
                check_node_restore_fence_outcome(x779, at780)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x779, at780).is_ok())
                    + usize::from(x779.is_null());
                refuse(
                    matched != 1,
                    at780,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at780.fail("unknown field");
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
    refuse(missing(v, "virt"), at, "missing field virt")?;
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
    for (k781, x782) in v.as_object().into_iter().flatten() {
        let at783 = &At::Key(at, k781);
        match k781.as_str() {
            "restart_application" => {
                refuse(!(x782.is_boolean()), at783, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x782.is_string()), at783, "not string")?;
                refuse(!fits(&RE_4, x782), at783, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x782, at783)?;
            }
            "operation_digest" => {
                check_manifest_digest(x782, at783)?;
            }
            "tenant_id" => {
                check_tenant_id(x782, at783)?;
            }
            "tenancy" => {
                check_tenancy(x782, at783)?;
            }
            "instance_uid" => {
                refuse(!(x782.is_string()), at783, "not string")?;
                refuse(!fits(&RE_4, x782), at783, "does not match ^[0-9a-f]{32}$")?;
            }
            "execution_id" => {
                check_execution_id(x782, at783)?;
            }
            "resume_mode" => {
                check_resume_mode(x782, at783)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x782, at783)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x782, at783)?;
            }
            "virt" => {
                check_tenant_virt(x782, at783)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x782, at783)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x782, at783)?;
            }
            "lease_expires_at" => {
                refuse(!(is_integer(x782)), at783, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x782)), at783, "not integer")?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x782)), at783, "not integer")?;
                refuse(below(x782, 0), at783, "below 0")?;
            }
            "network_authority" => {
                check_node_network_authority(x782, at783)?;
            }
            "archive_target" => {
                check_archive_target(x782, at783)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x782, at783)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x782, at783)?;
            }
            "expiry" => {
                check_restore_expiry(x782, at783)?;
            }
            "activation" => {
                check_restore_activation(x782, at783)?;
            }
            "inbound_hold" => {
                check_operation_id(x782, at783)?;
            }
            _ => {
                return at783.fail("unknown field");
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
    for (k784, x785) in v.as_object().into_iter().flatten() {
        let at786 = &At::Key(at, k784);
        match k784.as_str() {
            "kind" => {
                refuse(!(x785.is_string()), at786, "not string")?;
                refuse(
                    !(matches!(x785.as_str(), Some("restore_snapshot_configured"))),
                    at786,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x785.is_string()), at786, "not string")?;
                refuse(chars_below(x785, 1), at786, "shorter than 1 characters")?;
                refuse(chars_above(x785, 256), at786, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x785, at786)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x785, at786)?;
            }
            "mounts" => {
                refuse(!(x785.is_array()), at786, "not array")?;
                refuse(items_above(x785, 64), at786, "more than 64 items")?;
                for (i, x787) in x785.as_array().into_iter().flatten().enumerate() {
                    let at788 = &At::Index(at786, i);
                    check_node_mount_declaration(x787, at788)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x785, at786)?;
            }
            _ => {
                return at786.fail("unknown field");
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
    for (k789, x790) in v.as_object().into_iter().flatten() {
        let at791 = &At::Key(at, k789);
        match k789.as_str() {
            "kind" => {
                refuse(!(x790.is_string()), at791, "not string")?;
                refuse(
                    !(matches!(x790.as_str(), Some("restore_snapshot_registered"))),
                    at791,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x790, at791)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x790, at791)?;
            }
            "application" => {
                check_template_start(x790, at791)?;
            }
            "mounts" => {
                refuse(!(x790.is_array()), at791, "not array")?;
                refuse(items_above(x790, 64), at791, "more than 64 items")?;
                for (i, x792) in x790.as_array().into_iter().flatten().enumerate() {
                    let at793 = &At::Index(at791, i);
                    check_node_mount_declaration(x792, at793)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x790, at791)?;
            }
            _ => {
                return at791.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_startup_local(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k794, x795) in v.as_object().into_iter().flatten() {
        let at796 = &At::Key(at, k794);
        match k794.as_str() {
            "kind" => {
                refuse(!(x795.is_string()), at796, "not string")?;
                refuse(
                    !(matches!(x795.as_str(), Some("restore_startup_local"))),
                    at796,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x795.is_string()), at796, "not string")?;
                refuse(chars_below(x795, 1), at796, "shorter than 1 characters")?;
                refuse(chars_above(x795, 256), at796, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x795, at796)?;
            }
            "warm" => {
                check_node_warm_spec(x795, at796)?;
            }
            "mounts" => {
                refuse(!(x795.is_array()), at796, "not array")?;
                refuse(items_above(x795, 64), at796, "more than 64 items")?;
                for (i, x797) in x795.as_array().into_iter().flatten().enumerate() {
                    let at798 = &At::Index(at796, i);
                    check_node_mount_declaration(x797, at798)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x795, at796)?;
            }
            "toolkit_mounts" => {
                refuse(!(x795.is_array()), at796, "not array")?;
                refuse(items_above(x795, 8), at796, "more than 8 items")?;
                for (i, x799) in x795.as_array().into_iter().flatten().enumerate() {
                    let at800 = &At::Index(at796, i);
                    check_node_toolkit_mount(x799, at800)?;
                }
            }
            "export_path" => {
                refuse(!(x795.is_string()), at796, "not string")?;
                refuse(chars_below(x795, 2), at796, "shorter than 2 characters")?;
                refuse(
                    chars_above(x795, 4096),
                    at796,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at796.fail("unknown field");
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
    for (k801, x802) in v.as_object().into_iter().flatten() {
        let at803 = &At::Key(at, k801);
        match k801.as_str() {
            "kind" => {
                refuse(!(x802.is_string()), at803, "not string")?;
                refuse(
                    !(matches!(x802.as_str(), Some("restore_startup_registered"))),
                    at803,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x802, at803)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x802, at803)?;
            }
            "warm" => {
                check_node_warm_spec(x802, at803)?;
            }
            "application" => {
                check_template_start(x802, at803)?;
            }
            "mounts" => {
                refuse(!(x802.is_array()), at803, "not array")?;
                refuse(items_above(x802, 64), at803, "more than 64 items")?;
                for (i, x804) in x802.as_array().into_iter().flatten().enumerate() {
                    let at805 = &At::Index(at803, i);
                    check_node_mount_declaration(x804, at805)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x802, at803)?;
            }
            "toolkit_mounts" => {
                refuse(!(x802.is_array()), at803, "not array")?;
                refuse(items_above(x802, 8), at803, "more than 8 items")?;
                for (i, x806) in x802.as_array().into_iter().flatten().enumerate() {
                    let at807 = &At::Index(at803, i);
                    check_node_toolkit_mount(x806, at807)?;
                }
            }
            "export_path" => {
                refuse(!(x802.is_string()), at803, "not string")?;
                refuse(chars_below(x802, 2), at803, "shorter than 2 characters")?;
                refuse(
                    chars_above(x802, 4096),
                    at803,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at803.fail("unknown field");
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
    for (k808, x809) in v.as_object().into_iter().flatten() {
        let at810 = &At::Key(at, k808);
        match k808.as_str() {
            "state" => {
                check_node_restore_state(x809, at810)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x809, at810).is_ok())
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
    for (k811, x812) in v.as_object().into_iter().flatten() {
        let at813 = &At::Key(at, k811);
        match k811.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x812, at813)?;
            }
            "execution_id" => {
                check_execution_id(x812, at813)?;
            }
            "tenancy" => {
                check_tenancy(x812, at813)?;
            }
            "seq" => {
                check_node_sequence(x812, at813)?;
            }
            "resume_mode" => {
                check_resume_mode(x812, at813)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x812, at813)?;
            }
            "effective_network" => {
                check_node_effective_network(x812, at813)?;
            }
            "data_plane" => {
                check_data_plane_endpoint(x812, at813)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x812)), at813, "not integer")?;
            }
            "application_start" => {
                check_application_start(x812, at813)?;
            }
            "resources" => {
                check_resource_request(x812, at813)?;
            }
            _ => {
                return at813.fail("unknown field");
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
    for (k814, x815) in v.as_object().into_iter().flatten() {
        let at816 = &At::Key(at, k814);
        match k814.as_str() {
            "restart_application" => {
                refuse(!(x815.is_boolean()), at816, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x815.is_string()), at816, "not string")?;
                refuse(!fits(&RE_4, x815), at816, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x815, at816)?;
            }
            "operation_digest" => {
                check_manifest_digest(x815, at816)?;
            }
            "tenant_id" => {
                check_tenant_id(x815, at816)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x815, at816)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x815, at816)?;
            }
            "network_authority" => {
                check_node_network_authority(x815, at816)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x815)), at816, "not integer")?;
                refuse(below(x815, 1), at816, "below 1")?;
                refuse(above(x815, 32), at816, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x815)), at816, "not integer")?;
                refuse(below(x815, 1), at816, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x815, at816)?;
            }
            _ => {
                return at816.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_retirement(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    refuse(missing(v, "ends"), at, "missing field ends")?;
    refuse(missing(v, "restores"), at, "missing field restores")?;
    refuse(missing(v, "pending"), at, "missing field pending")?;
    for (k817, x818) in v.as_object().into_iter().flatten() {
        let at819 = &At::Key(at, k817);
        match k817.as_str() {
            "node" => {
                check_node_record(x818, at819)?;
            }
            "ends" => {
                refuse(!(is_integer(x818)), at819, "not integer")?;
                refuse(below(x818, 0), at819, "below 0")?;
            }
            "restores" => {
                refuse(!(is_integer(x818)), at819, "not integer")?;
                refuse(below(x818, 0), at819, "below 0")?;
            }
            "pending" => {
                refuse(!(is_integer(x818)), at819, "not integer")?;
                refuse(below(x818, 0), at819, "below 0")?;
            }
            _ => {
                return at819.fail("unknown field");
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
    for (k820, x821) in v.as_object().into_iter().flatten() {
        let at822 = &At::Key(at, k820);
        match k820.as_str() {
            "mutation" => {
                check_node_mutation_request(x821, at822)?;
            }
            "execution_id" => {
                check_execution_id(x821, at822)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x821, at822)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x821, at822)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x821, at822)?;
            }
            _ => {
                return at822.fail("unknown field");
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
    for (k823, x824) in v.as_object().into_iter().flatten() {
        let at825 = &At::Key(at, k823);
        match k823.as_str() {
            "operation_id" => {
                check_operation_id(x824, at825)?;
            }
            "blocks" => {
                refuse(!(is_integer(x824)), at825, "not integer")?;
                refuse(below(x824, 0), at825, "below 0")?;
            }
            "installs_revision" => {
                refuse(!(is_integer(x824)), at825, "not integer")?;
                refuse(below(x824, 1), at825, "below 1")?;
            }
            _ => {
                return at825.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rootfs_checkpoint_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k826, x827) in v.as_object().into_iter().flatten() {
        let at828 = &At::Key(at, k826);
        match k826.as_str() {
            "mutation" => {
                check_node_mutation_request(x827, at828)?;
            }
            _ => {
                return at828.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_run_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k829, x830) in v.as_object().into_iter().flatten() {
        let at831 = &At::Key(at, k829);
        match k829.as_str() {
            "tenancy" => {
                check_tenancy(x830, at831)?;
            }
            "execution_id" => {
                check_execution_id(x830, at831)?;
            }
            _ => {
                return at831.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k832, x833) in v.as_object().into_iter().flatten() {
        let at834 = &At::Key(at, k832);
        match k832.as_str() {
            "export_path" => {
                refuse(!(x833.is_string()), at834, "not string")?;
                refuse(chars_below(x833, 2), at834, "shorter than 2 characters")?;
                refuse(
                    chars_above(x833, 4096),
                    at834,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x833.is_array()), at834, "not array")?;
                refuse(items_above(x833, 16), at834, "more than 16 items")?;
                for (i, x835) in x833.as_array().into_iter().flatten().enumerate() {
                    let at836 = &At::Index(at834, i);
                    check_node_export(x835, at836)?;
                }
            }
            _ => {
                return at834.fail("unknown field");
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
    for (k837, x838) in v.as_object().into_iter().flatten() {
        let at839 = &At::Key(at, k837);
        match k837.as_str() {
            "mutation" => {
                check_node_mutation_request(x838, at839)?;
            }
            "labels" => {
                refuse(!(x838.is_object()), at839, "not object")?;
                for (k840, x841) in x838.as_object().into_iter().flatten() {
                    let at842 = &At::Key(at839, k840);
                    refuse(!(x841.is_string()), at842, "not string")?;
                }
            }
            "lifecycle" => {
                check_lifecycle_policy(x838, at839)?;
            }
            _ => {
                return at839.fail("unknown field");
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
    for (k843, x844) in v.as_object().into_iter().flatten() {
        let at845 = &At::Key(at, k843);
        match k843.as_str() {
            "tenant_id" => {
                check_tenant_id(x844, at845)?;
            }
            "cursor" => {
                refuse(
                    !(x844.is_string() || x844.is_null()),
                    at845,
                    "not string or null",
                )?;
            }
            "limit" => {
                refuse(!(is_integer(x844)), at845, "not integer")?;
                refuse(below(x844, 1), at845, "below 1")?;
                refuse(above(x844, 1000), at845, "above 1000")?;
            }
            "labels" => {
                refuse(!(x844.is_object()), at845, "not object")?;
                refuse(fields_above(x844, 16), at845, "more than 16 fields")?;
                for (k846, x847) in x844.as_object().into_iter().flatten() {
                    let at848 = &At::Key(at845, k846);
                    refuse(!(x847.is_string()), at848, "not string")?;
                }
            }
            "states" => {
                refuse(!(x844.is_array()), at845, "not array")?;
                refuse(items_above(x844, 32), at845, "more than 32 items")?;
                for (i, x849) in x844.as_array().into_iter().flatten().enumerate() {
                    let at850 = &At::Index(at845, i);
                    check_node_sandbox_lifecycle(x849, at850)?;
                }
            }
            _ => {
                return at845.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_query_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k851, x852) in v.as_object().into_iter().flatten() {
        let at853 = &At::Key(at, k851);
        match k851.as_str() {
            "sandboxes" => {
                refuse(!(x852.is_array()), at853, "not array")?;
                for (i, x854) in x852.as_array().into_iter().flatten().enumerate() {
                    let at855 = &At::Index(at853, i);
                    check_node_sandbox_record(x854, at855)?;
                }
            }
            "next_cursor" => {
                refuse(
                    !(x852.is_string() || x852.is_null()),
                    at853,
                    "not string or null",
                )?;
            }
            _ => {
                return at853.fail("unknown field");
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
    for (k856, x857) in v.as_object().into_iter().flatten() {
        let at858 = &At::Key(at, k856);
        match k856.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x857, at858)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x857, at858).is_ok())
                    + usize::from(x857.is_null());
                refuse(
                    matched != 1,
                    at858,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x857, at858)?;
            }
            "template_ref" => {
                refuse(!(x857.is_string()), at858, "not string")?;
            }
            "tools_image" => {
                check_node_image_digest(x857, at858)?;
            }
            "backend" => {
                check_node_backend(x857, at858)?;
            }
            "cpu_template" => {
                refuse(!(x857.is_string()), at858, "not string")?;
                refuse(chars_below(x857, 1), at858, "shorter than 1 characters")?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x857, at858)?;
            }
            "tenancy" => {
                check_tenancy(x857, at858)?;
            }
            "owner" => {
                check_node_instance_key(x857, at858)?;
            }
            "seq" => {
                check_node_sequence(x857, at858)?;
            }
            "resources" => {
                check_resource_request(x857, at858)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x857)), at858, "not integer")?;
                refuse(below(x857, 1), at858, "below 1")?;
                refuse(above(x857, 32), at858, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x857, at858)?;
            }
            "class" => {
                check_sandbox_class(x857, at858)?;
            }
            "limits" => {
                check_sandbox_limits(x857, at858)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x857, at858)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x857, at858)?;
            }
            "labels" => {
                refuse(!(x857.is_object()), at858, "not object")?;
                for (k859, x860) in x857.as_object().into_iter().flatten() {
                    let at861 = &At::Key(at858, k859);
                    refuse(!(x860.is_string()), at861, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x857, at858)?;
            }
            "effective_network" => {
                check_node_effective_network(x857, at858)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x857, at858).is_ok())
                    + usize::from(x857.is_null());
                refuse(
                    matched != 1,
                    at858,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x857, at858).is_ok())
                    + usize::from(x857.is_null());
                refuse(
                    matched != 1,
                    at858,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x857, at858).is_ok())
                    + usize::from(x857.is_null());
                refuse(
                    matched != 1,
                    at858,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                check_artifact_id(x857, at858)?;
            }
            "application_start" => {
                check_application_start(x857, at858)?;
            }
            "warm_key" => {
                check_warm_key(x857, at858)?;
            }
            "end_reason" => {
                check_sandbox_end_reason(x857, at858)?;
            }
            "ended_here" => {
                refuse(!(x857.is_boolean()), at858, "not boolean")?;
            }
            "archive_in_flight" => {
                refuse(!(x857.is_boolean()), at858, "not boolean")?;
            }
            "mounts" => {
                refuse(!(x857.is_array()), at858, "not array")?;
                refuse(items_above(x857, 64), at858, "more than 64 items")?;
                for (i, x862) in x857.as_array().into_iter().flatten().enumerate() {
                    let at863 = &At::Index(at858, i);
                    check_node_mount_declaration(x862, at863)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x857, at858)?;
            }
            "toolkit_mounts" => {
                refuse(!(x857.is_array()), at858, "not array")?;
                refuse(items_above(x857, 8), at858, "more than 8 items")?;
                for (i, x864) in x857.as_array().into_iter().flatten().enumerate() {
                    let at865 = &At::Index(at858, i);
                    check_node_toolkit_mount(x864, at865)?;
                }
            }
            "export_path" => {
                refuse(!(x857.is_string()), at858, "not string")?;
                refuse(chars_below(x857, 2), at858, "shorter than 2 characters")?;
                refuse(
                    chars_above(x857, 4096),
                    at858,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x857.is_array()), at858, "not array")?;
                refuse(items_above(x857, 16), at858, "more than 16 items")?;
                for (i, x866) in x857.as_array().into_iter().flatten().enumerate() {
                    let at867 = &At::Index(at858, i);
                    check_node_export(x866, at867)?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x857, at858)?;
            }
            "created_at" => {
                refuse(!(is_integer(x857)), at858, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x857)), at858, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x857)), at858, "not integer")?;
            }
            _ => {
                return at858.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sequence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_15, v), at, "does not match ^[1-9][0-9]{0,18}$")?;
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
    refuse(!fits(&RE_16, v), at, "does not match ^[a-z0-9]{8}$")?;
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
    for (k868, x869) in v.as_object().into_iter().flatten() {
        let at870 = &At::Key(at, k868);
        match k868.as_str() {
            "restart_application" => {
                refuse(!(x869.is_boolean()), at870, "not boolean")?;
            }
            "env" => {
                refuse(!(x869.is_object()), at870, "not object")?;
                refuse(fields_above(x869, 128), at870, "more than 128 fields")?;
                for (k871, x872) in x869.as_object().into_iter().flatten() {
                    let at873 = &At::Key(at870, k871);
                    refuse(!(x872.is_string()), at873, "not string")?;
                    refuse(
                        chars_above(x872, 32768),
                        at873,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "budget_ms" => {
                refuse(!(is_integer(x869)), at870, "not integer")?;
                refuse(below(x869, 1), at870, "below 1")?;
            }
            "request_id" => {
                refuse(!(x869.is_string()), at870, "not string")?;
                refuse(!fits(&RE_4, x869), at870, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x869, at870)?;
            }
            "operation_id" => {
                check_operation_id(x869, at870)?;
            }
            "tenant_id" => {
                check_tenant_id(x869, at870)?;
            }
            "key" => {
                check_warm_key(x869, at870)?;
            }
            "resources" => {
                check_resource_request(x869, at870)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x869, at870)?;
            }
            "network" => {
                check_node_network_input(x869, at870)?;
            }
            "labels" => {
                refuse(!(x869.is_object()), at870, "not object")?;
                for (k874, x875) in x869.as_object().into_iter().flatten() {
                    let at876 = &At::Key(at870, k874);
                    refuse(!(x875.is_string()), at876, "not string")?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x869, at870)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x869, at870)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x869, at870)?;
            }
            "mounts" => {
                refuse(!(x869.is_array()), at870, "not array")?;
                refuse(items_above(x869, 16), at870, "more than 16 items")?;
                for (i, x877) in x869.as_array().into_iter().flatten().enumerate() {
                    let at878 = &At::Index(at870, i);
                    check_node_mount_declaration(x877, at878)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x869, at870)?;
            }
            "toolkit_mounts" => {
                refuse(!(x869.is_array()), at870, "not array")?;
                refuse(items_above(x869, 8), at870, "more than 8 items")?;
                for (i, x879) in x869.as_array().into_iter().flatten().enumerate() {
                    let at880 = &At::Index(at870, i);
                    check_node_toolkit_mount(x879, at880)?;
                }
            }
            "export_path" => {
                refuse(!(x869.is_string()), at870, "not string")?;
                refuse(chars_below(x869, 2), at870, "shorter than 2 characters")?;
                refuse(
                    chars_above(x869, 4096),
                    at870,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at870.fail("unknown field");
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
    for (k881, x882) in v.as_object().into_iter().flatten() {
        let at883 = &At::Key(at, k881);
        match k881.as_str() {
            "outcome" => {
                check_node_take_outcome(x882, at883)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x882, at883).is_ok())
                    + usize::from(x882.is_null());
                refuse(
                    matched != 1,
                    at883,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x882, at883).is_ok())
                    + usize::from(x882.is_null());
                refuse(
                    matched != 1,
                    at883,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at883.fail("unknown field");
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
    for (k884, x885) in v.as_object().into_iter().flatten() {
        let at886 = &At::Key(at, k884);
        match k884.as_str() {
            "mutation" => {
                check_node_mutation_request(x885, at886)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x885, at886)?;
            }
            "workload" => {
                check_node_workload(x885, at886)?;
            }
            "resources" => {
                check_resource_request(x885, at886)?;
            }
            "artifact_id" => {
                check_artifact_id(x885, at886)?;
            }
            "class" => {
                let matched = usize::from(check_node_class(x885, at886).is_ok())
                    + usize::from(x885.is_null());
                refuse(
                    matched != 1,
                    at886,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x885, at886)?;
            }
            "hydrate" => {
                refuse(!(x885.is_boolean()), at886, "not boolean")?;
            }
            _ => {
                return at886.fail("unknown field");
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
    for (k887, x888) in v.as_object().into_iter().flatten() {
        let at889 = &At::Key(at, k887);
        match k887.as_str() {
            "mutation" => {
                check_node_mutation_request(x888, at889)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x888, at889)?;
            }
            "object_compression" => {
                check_object_compression(x888, at889)?;
            }
            "origin" => {
                refuse(!(x888.is_string()), at889, "not string")?;
                refuse(chars_below(x888, 1), at889, "shorter than 1 characters")?;
                refuse(chars_above(x888, 128), at889, "longer than 128 characters")?;
            }
            "source" => {
                check_registered_template_ref(x888, at889)?;
            }
            "startup" => {
                check_node_publish_startup(x888, at889)?;
            }
            "drop_page_cache" => {
                refuse(!(x888.is_boolean()), at889, "not boolean")?;
            }
            _ => {
                return at889.fail("unknown field");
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
    for (k890, x891) in v.as_object().into_iter().flatten() {
        let at892 = &At::Key(at, k890);
        match k890.as_str() {
            "manifest_digest" => {
                check_manifest_digest(x891, at892)?;
            }
            "manifest" => {
                refuse(!(x891.is_object()), at892, "not object")?;
            }
            "lower_manifests" => {
                refuse(!(x891.is_array()), at892, "not array")?;
                refuse(items_above(x891, 5), at892, "more than 5 items")?;
                for (i, x893) in x891.as_array().into_iter().flatten().enumerate() {
                    let at894 = &At::Index(at892, i);
                    refuse(!(x893.is_object()), at894, "not object")?;
                }
            }
            "images" => {
                refuse(!(x891.is_array()), at892, "not array")?;
                refuse(items_below(x891, 1), at892, "fewer than 1 items")?;
                refuse(items_above(x891, 6), at892, "more than 6 items")?;
                for (i, x895) in x891.as_array().into_iter().flatten().enumerate() {
                    let at896 = &At::Index(at892, i);
                    check_published_image(x895, at896)?;
                }
            }
            "tools_drive_digest" => {
                refuse(!(x891.is_string()), at892, "not string")?;
                refuse(
                    !fits(&RE_3, x891),
                    at892,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "copies" => {
                refuse(!(x891.is_array()), at892, "not array")?;
                refuse(items_above(x891, 4096), at892, "more than 4096 items")?;
                for (i, x897) in x891.as_array().into_iter().flatten().enumerate() {
                    let at898 = &At::Index(at892, i);
                    check_object_copy_ref(x897, at898)?;
                }
            }
            "durable_location" => {
                refuse(!(x891.is_string()), at892, "not string")?;
                refuse(chars_below(x891, 1), at892, "shorter than 1 characters")?;
            }
            "virtual_size" => {
                refuse(!(is_integer(x891)), at892, "not integer")?;
                refuse(below(x891, 0), at892, "below 0")?;
            }
            "startup" => {
                check_sealed_artifact_descriptor(x891, at892)?;
            }
            _ => {
                return at892.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k899, x900) in v.as_object().into_iter().flatten() {
        let at901 = &At::Key(at, k899);
        match k899.as_str() {
            "operation_id" => {
                check_operation_id(x900, at901)?;
            }
            "state" => {
                check_node_toolkit_build_state(x900, at901)?;
            }
            "digest" => {
                check_node_image_digest(x900, at901)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x900)), at901, "not integer")?;
                refuse(below(x900, 1), at901, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x900, at901)?;
            }
            "origin" => {
                refuse(!(x900.is_string()), at901, "not string")?;
                refuse(chars_below(x900, 1), at901, "shorter than 1 characters")?;
                refuse(chars_above(x900, 256), at901, "longer than 256 characters")?;
            }
            "error" => {
                refuse(!(x900.is_string()), at901, "not string")?;
                refuse(
                    chars_above(x900, 4096),
                    at901,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at901.fail("unknown field");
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
    for (k902, x903) in v.as_object().into_iter().flatten() {
        let at904 = &At::Key(at, k902);
        match k902.as_str() {
            "operation_id" => {
                check_operation_id(x903, at904)?;
            }
            "toolkit" => {
                check_artifact_id(x903, at904)?;
            }
            "tenant_id" => {
                check_tenant_id(x903, at904)?;
            }
            "source" => {
                check_node_toolkit_source(x903, at904)?;
            }
            "format" => {
                check_node_toolkit_format(x903, at904)?;
            }
            "extract" => {
                refuse(!(x903.is_boolean()), at904, "not boolean")?;
            }
            "owner" => {
                check_node_toolkit_owner(x903, at904)?;
            }
            "max_image_bytes" => {
                refuse(!(is_integer(x903)), at904, "not integer")?;
                refuse(below(x903, 4096), at904, "below 4096")?;
            }
            "deadline_ms" => {
                refuse(!(is_integer(x903)), at904, "not integer")?;
                refuse(below(x903, 0), at904, "below 0")?;
            }
            "allowed_hosts" => {
                refuse(!(x903.is_array()), at904, "not array")?;
                refuse(items_above(x903, 256), at904, "more than 256 items")?;
                for (i, x905) in x903.as_array().into_iter().flatten().enumerate() {
                    let at906 = &At::Index(at904, i);
                    refuse(!(x905.is_string()), at906, "not string")?;
                    refuse(chars_below(x905, 1), at906, "shorter than 1 characters")?;
                    refuse(chars_above(x905, 253), at906, "longer than 253 characters")?;
                }
            }
            _ => {
                return at904.fail("unknown field");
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
    for (k907, x908) in v.as_object().into_iter().flatten() {
        let at909 = &At::Key(at, k907);
        match k907.as_str() {
            "toolkit" => {
                check_artifact_id(x908, at909)?;
            }
            "digest" => {
                check_node_image_digest(x908, at909)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x908)), at909, "not integer")?;
                refuse(below(x908, 1), at909, "below 1")?;
            }
            "path" => {
                refuse(!(x908.is_string()), at909, "not string")?;
                refuse(chars_below(x908, 2), at909, "shorter than 2 characters")?;
                refuse(
                    chars_above(x908, 4096),
                    at909,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_node_toolkit_mount_mode(x908, at909)?;
            }
            "index" => {
                refuse(!(is_integer(x908)), at909, "not integer")?;
                refuse(below(x908, 0), at909, "below 0")?;
                refuse(above(x908, 23), at909, "above 23")?;
            }
            "copy" => {
                refuse(!(x908.is_string()), at909, "not string")?;
                refuse(!fits(&RE_4, x908), at909, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at909.fail("unknown field");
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
    for (k910, x911) in v.as_object().into_iter().flatten() {
        let at912 = &At::Key(at, k910);
        match k910.as_str() {
            "uid" => {
                refuse(!(is_integer(x911)), at912, "not integer")?;
                refuse(below(x911, 0), at912, "below 0")?;
                refuse(above(x911, 4294967294), at912, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x911)), at912, "not integer")?;
                refuse(below(x911, 0), at912, "below 0")?;
                refuse(above(x911, 4294967294), at912, "above 4294967294")?;
            }
            _ => {
                return at912.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k913, x914) in v.as_object().into_iter().flatten() {
        let at915 = &At::Key(at, k913);
        match k913.as_str() {
            "url" => {
                refuse(!(x914.is_string()), at915, "not string")?;
                refuse(chars_below(x914, 8), at915, "shorter than 8 characters")?;
                refuse(
                    chars_above(x914, 4096),
                    at915,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x914.is_string()), at915, "not string")?;
                refuse(chars_below(x914, 8), at915, "shorter than 8 characters")?;
                refuse(
                    chars_above(x914, 1024),
                    at915,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x914.is_string()), at915, "not string")?;
                refuse(chars_below(x914, 1), at915, "shorter than 1 characters")?;
                refuse(chars_above(x914, 64), at915, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x914.is_string()), at915, "not string")?;
                refuse(chars_below(x914, 1), at915, "shorter than 1 characters")?;
                refuse(chars_above(x914, 256), at915, "longer than 256 characters")?;
            }
            "secret_access_key" => {
                refuse(!(x914.is_string()), at915, "not string")?;
                refuse(chars_below(x914, 1), at915, "shorter than 1 characters")?;
                refuse(
                    chars_above(x914, 1024),
                    at915,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x914.is_string()), at915, "not string")?;
                refuse(chars_below(x914, 1), at915, "shorter than 1 characters")?;
                refuse(
                    chars_above(x914, 4096),
                    at915,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at915.fail("unknown field");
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
    for (k916, x917) in v.as_object().into_iter().flatten() {
        let at918 = &At::Key(at, k916);
        match k916.as_str() {
            "mutation" => {
                check_node_mutation_request(x917, at918)?;
            }
            "expected_instance" => {
                check_node_instance_key(x917, at918)?;
            }
            "run" => {
                check_node_run_fence(x917, at918)?;
            }
            "update" => {
                check_update_environment_request(x917, at918)?;
            }
            _ => {
                return at918.fail("unknown field");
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
    for (k919, x920) in v.as_object().into_iter().flatten() {
        let at921 = &At::Key(at, k919);
        match k919.as_str() {
            "mutation" => {
                check_node_mutation_request(x920, at921)?;
            }
            "expected_instance" => {
                check_node_instance_key(x920, at921)?;
            }
            "run" => {
                check_node_run_fence(x920, at921)?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x920)), at921, "not integer")?;
                refuse(below(x920, 1), at921, "below 1")?;
            }
            "network" => {
                check_node_network_input(x920, at921)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x920)), at921, "not integer")?;
                refuse(below(x920, 1), at921, "below 1")?;
                refuse(above(x920, 30000), at921, "above 30000")?;
            }
            _ => {
                return at921.fail("unknown field");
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
    for (k922, x923) in v.as_object().into_iter().flatten() {
        let at924 = &At::Key(at, k922);
        match k922.as_str() {
            "tenant_id" => {
                check_tenant_id(x923, at924)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x923, at924)?;
            }
            _ => {
                return at924.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_kill_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k925, x926) in v.as_object().into_iter().flatten() {
        let at927 = &At::Key(at, k925);
        match k925.as_str() {
            "outcome" => {
                check_node_warm_kill_outcome(x926, at927)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x926, at927).is_ok())
                    + usize::from(x926.is_null());
                refuse(
                    matched != 1,
                    at927,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at927.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k928, x929) in v.as_object().into_iter().flatten() {
        let at930 = &At::Key(at, k928);
        match k928.as_str() {
            "tenant_id" => {
                check_tenant_id(x929, at930)?;
            }
            "key" => {
                check_warm_key(x929, at930)?;
            }
            _ => {
                return at930.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k931, x932) in v.as_object().into_iter().flatten() {
        let at933 = &At::Key(at, k931);
        match k931.as_str() {
            "sandboxes" => {
                refuse(!(x932.is_array()), at933, "not array")?;
                refuse(items_above(x932, 1024), at933, "more than 1024 items")?;
                for (i, x934) in x932.as_array().into_iter().flatten().enumerate() {
                    let at935 = &At::Index(at933, i);
                    check_node_warm_listed(x934, at935)?;
                }
            }
            "truncated" => {
                refuse(!(x932.is_boolean()), at933, "not boolean")?;
            }
            _ => {
                return at933.fail("unknown field");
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
    for (k936, x937) in v.as_object().into_iter().flatten() {
        let at938 = &At::Key(at, k936);
        match k936.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x937, at938)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x937)), at938, "not integer")?;
                refuse(below(x937, 0), at938, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x937.is_boolean()), at938, "not boolean")?;
            }
            _ => {
                return at938.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_spec(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k939, x940) in v.as_object().into_iter().flatten() {
        let at941 = &At::Key(at, k939);
        match k939.as_str() {
            "key" => {
                check_warm_key(x940, at941)?;
            }
            "frozen" => {
                refuse(!(x940.is_boolean()), at941, "not boolean")?;
            }
            "network_open" => {
                refuse(!(x940.is_boolean()), at941, "not boolean")?;
            }
            _ => {
                return at941.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_watch_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "epoch"), at, "missing field epoch")?;
    refuse(missing(v, "reset"), at, "missing field reset")?;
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
    refuse(missing(v, "more"), at, "missing field more")?;
    refuse(missing(v, "events"), at, "missing field events")?;
    for (k942, x943) in v.as_object().into_iter().flatten() {
        let at944 = &At::Key(at, k942);
        match k942.as_str() {
            "epoch" => {
                check_feed_epoch(x943, at944)?;
            }
            "reset" => {
                refuse(!(x943.is_boolean()), at944, "not boolean")?;
            }
            "more" => {
                refuse(!(x943.is_boolean()), at944, "not boolean")?;
            }
            "requested_after" => {
                refuse(!(is_integer(x943)), at944, "not integer")?;
                refuse(below(x943, 0), at944, "below 0")?;
            }
            "current_revision" => {
                refuse(!(is_integer(x943)), at944, "not integer")?;
                refuse(below(x943, 0), at944, "below 0")?;
            }
            "events" => {
                refuse(!(x943.is_array()), at944, "not array")?;
                for (i, x945) in x943.as_array().into_iter().flatten().enumerate() {
                    let at946 = &At::Index(at944, i);
                    check_node_watch_event(x945, at946)?;
                }
            }
            _ => {
                return at944.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_watch_event(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    for (k947, x948) in v.as_object().into_iter().flatten() {
        let at949 = &At::Key(at, k947);
        match k947.as_str() {
            "revision" => {
                refuse(!(is_integer(x948)), at949, "not integer")?;
                refuse(below(x948, 1), at949, "below 1")?;
            }
            "node" => {
                check_node_record(x948, at949)?;
            }
            _ => {
                return at949.fail("unknown field");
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
    for (k950, x951) in v.as_object().into_iter().flatten() {
        let at952 = &At::Key(at, k950);
        match k950.as_str() {
            "restart_application" => {
                refuse(!(x951.is_boolean()), at952, "not boolean")?;
            }
            "tenant_id" => {
                check_tenant_id(x951, at952)?;
            }
            "start" => {
                check_node_start(x951, at952)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x951)), at952, "not integer")?;
                refuse(below(x951, 1), at952, "below 1")?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x951, at952)?;
            }
            "network" => {
                check_node_network_input(x951, at952)?;
            }
            "labels" => {
                refuse(!(x951.is_object()), at952, "not object")?;
                for (k953, x954) in x951.as_object().into_iter().flatten() {
                    let at955 = &At::Key(at952, k953);
                    refuse(!(x954.is_string()), at955, "not string")?;
                }
            }
            "class" => {
                check_sandbox_class(x951, at952)?;
            }
            "limits" => {
                check_sandbox_limits(x951, at952)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x951, at952)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x951, at952)?;
            }
            "remote_memory" => {
                refuse(!(x951.is_array()), at952, "not array")?;
                refuse(items_above(x951, 1), at952, "more than 1 items")?;
                refuse(!unique(x951), at952, "items repeat")?;
                for (i, x956) in x951.as_array().into_iter().flatten().enumerate() {
                    let at957 = &At::Index(at952, i);
                    check_remote_memory_backend(x956, at957)?;
                }
            }
            "rootfs" => {
                check_rootfs_realizations(x951, at952)?;
            }
            "archive_target" => {
                check_archive_target(x951, at952)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x951)), at952, "not integer")?;
                refuse(below(x951, 0), at952, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x951, at952)?;
            }
            "env" => {
                refuse(!(x951.is_object()), at952, "not object")?;
                refuse(fields_above(x951, 128), at952, "more than 128 fields")?;
                for (k958, x959) in x951.as_object().into_iter().flatten() {
                    let at960 = &At::Key(at952, k958);
                    refuse(!(x959.is_string()), at960, "not string")?;
                    refuse(
                        chars_above(x959, 32768),
                        at960,
                        "longer than 32768 characters",
                    )?;
                }
            }
            _ => {
                return at952.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_nodes_heard(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k961, x962) in v.as_object().into_iter().flatten() {
        let at963 = &At::Key(at, k961);
        match k961.as_str() {
            "nodes" => {
                refuse(!(x962.is_array()), at963, "not array")?;
                for (i, x964) in x962.as_array().into_iter().flatten().enumerate() {
                    let at965 = &At::Index(at963, i);
                    check_node_heard(x964, at965)?;
                }
            }
            _ => {
                return at963.fail("unknown field");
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
    for (k966, x967) in v.as_object().into_iter().flatten() {
        let at968 = &At::Key(at, k966);
        match k966.as_str() {
            "name" => {
                check_origin_object_name(x967, at968)?;
            }
            "copy" => {
                check_copy_id(x967, at968)?;
            }
            "new" => {
                refuse(!(x967.is_boolean()), at968, "not boolean")?;
            }
            _ => {
                return at968.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reached"), at, "missing field reached")?;
    for (k969, x970) in v.as_object().into_iter().flatten() {
        let at971 = &At::Key(at, k969);
        match k969.as_str() {
            "reached" => {
                refuse(!(x970.is_array()), at971, "not array")?;
                for (i, x972) in x970.as_array().into_iter().flatten().enumerate() {
                    let at973 = &At::Index(at971, i);
                    check_origin_object_key(x972, at973)?;
                }
            }
            _ => {
                return at971.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k974, x975) in v.as_object().into_iter().flatten() {
        let at976 = &At::Key(at, k974);
        match k974.as_str() {
            "keys" => {
                refuse(!(x975.is_array()), at976, "not array")?;
                refuse(items_above(x975, 1000), at976, "more than 1000 items")?;
                for (i, x977) in x975.as_array().into_iter().flatten().enumerate() {
                    let at978 = &At::Index(at976, i);
                    check_origin_object_key(x977, at978)?;
                }
            }
            _ => {
                return at976.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_changes(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operations"), at, "missing field operations")?;
    for (k979, x980) in v.as_object().into_iter().flatten() {
        let at981 = &At::Key(at, k979);
        match k979.as_str() {
            "operations" => {
                refuse(!(x980.is_array()), at981, "not array")?;
                for (i, x982) in x980.as_array().into_iter().flatten().enumerate() {
                    let at983 = &At::Index(at981, i);
                    check_internal_operation_view(x982, at983)?;
                }
            }
            _ => {
                return at981.fail("unknown field");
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
    for (k984, x985) in v.as_object().into_iter().flatten() {
        let at986 = &At::Key(at, k984);
        match k984.as_str() {
            "operation_id" => {
                check_operation_id(x985, at986)?;
            }
            "tenant_id" => {
                check_tenant_id(x985, at986)?;
            }
            "idempotency_key" => {
                refuse(!(x985.is_string()), at986, "not string")?;
                refuse(chars_below(x985, 1), at986, "shorter than 1 characters")?;
                refuse(chars_above(x985, 256), at986, "longer than 256 characters")?;
            }
            "request_digest" => {
                check_manifest_digest(x985, at986)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x985, at986).is_ok())
                    + usize::from(x985.is_null());
                refuse(
                    matched != 1,
                    at986,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x985, at986)?;
            }
            "requested_completion" => {
                check_requested_completion(x985, at986)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x985, at986).is_ok())
                    + usize::from(x985.is_null());
                refuse(
                    matched != 1,
                    at986,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x985, at986).is_ok())
                    + usize::from(x985.is_null());
                refuse(
                    matched != 1,
                    at986,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x985.is_array()), at986, "not array")?;
                for (i, x987) in x985.as_array().into_iter().flatten().enumerate() {
                    let at988 = &At::Index(at986, i);
                    check_internal_operation_child(x987, at988)?;
                }
            }
            "deadline" => {
                refuse(!(is_integer(x985)), at986, "not integer")?;
            }
            _ => {
                return at986.fail("unknown field");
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
    for (k989, x990) in v.as_object().into_iter().flatten() {
        let at991 = &At::Key(at, k989);
        match k989.as_str() {
            "global_revision" => {
                refuse(!(is_integer(x990)), at991, "not integer")?;
                refuse(below(x990, 1), at991, "below 1")?;
            }
            "operation" => {
                check_internal_operation_view(x990, at991)?;
            }
            _ => {
                return at991.fail("unknown field");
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
    for (k992, x993) in v.as_object().into_iter().flatten() {
        let at994 = &At::Key(at, k992);
        match k992.as_str() {
            "current_revision" => {
                refuse(!(is_integer(x993)), at994, "not integer")?;
                refuse(below(x993, 0), at994, "below 0")?;
            }
            "events" => {
                refuse(!(x993.is_array()), at994, "not array")?;
                for (i, x995) in x993.as_array().into_iter().flatten().enumerate() {
                    let at996 = &At::Index(at994, i);
                    check_operation_event(x995, at996)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x993) || x993.is_null()),
                    at994,
                    "not integer or null",
                )?;
            }
            _ => {
                return at994.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_failure_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k997, x998) in v.as_object().into_iter().flatten() {
        let at999 = &At::Key(at, k997);
        match k997.as_str() {
            "error" => {
                check_internal_error(x998, at999)?;
            }
            "caller" => {
                check_node_instance_key(x998, at999)?;
            }
            _ => {
                return at999.fail("unknown field");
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

fn check_operation_known(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    for (k1000, x1001) in v.as_object().into_iter().flatten() {
        let at1002 = &At::Key(at, k1000);
        match k1000.as_str() {
            "operation_id" => {
                check_operation_id(x1001, at1002)?;
            }
            "revision" => {
                refuse(!(is_integer(x1001)), at1002, "not integer")?;
                refuse(below(x1001, 0), at1002, "below 0")?;
            }
            _ => {
                return at1002.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_lease(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "granted"), at, "missing field granted")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "lease_until"), at, "missing field lease_until")?;
    for (k1003, x1004) in v.as_object().into_iter().flatten() {
        let at1005 = &At::Key(at, k1003);
        match k1003.as_str() {
            "operation_id" => {
                check_operation_id(x1004, at1005)?;
            }
            "granted" => {
                refuse(!(x1004.is_boolean()), at1005, "not boolean")?;
            }
            "holder" => {
                refuse(!(x1004.is_string()), at1005, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1004)), at1005, "not integer")?;
                refuse(below(x1004, 1), at1005, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1004)), at1005, "not integer")?;
            }
            _ => {
                return at1005.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_lease_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "ttl_secs"), at, "missing field ttl_secs")?;
    for (k1006, x1007) in v.as_object().into_iter().flatten() {
        let at1008 = &At::Key(at, k1006);
        match k1006.as_str() {
            "holder" => {
                refuse(!(x1007.is_string()), at1008, "not string")?;
                refuse(chars_below(x1007, 1), at1008, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1007, 256),
                    at1008,
                    "longer than 256 characters",
                )?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x1007)), at1008, "not integer")?;
                refuse(below(x1007, 1), at1008, "below 1")?;
                refuse(above(x1007, 3600), at1008, "above 3600")?;
            }
            _ => {
                return at1008.fail("unknown field");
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

fn check_operation_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operations"), at, "missing field operations")?;
    for (k1009, x1010) in v.as_object().into_iter().flatten() {
        let at1011 = &At::Key(at, k1009);
        match k1009.as_str() {
            "operations" => {
                refuse(!(x1010.is_array()), at1011, "not array")?;
                refuse(items_above(x1010, 512), at1011, "more than 512 items")?;
                for (i, x1012) in x1010.as_array().into_iter().flatten().enumerate() {
                    let at1013 = &At::Index(at1011, i);
                    check_operation_known(x1012, at1013)?;
                }
            }
            _ => {
                return at1011.fail("unknown field");
            }
        }
    }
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
    for (k1014, x1015) in v.as_object().into_iter().flatten() {
        let at1016 = &At::Key(at, k1014);
        match k1014.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x1015)), at1016, "not integer")?;
                refuse(below(x1015, 1), at1016, "below 1")?;
            }
            "holder" => {
                refuse(!(x1015.is_string()), at1016, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x1015)), at1016, "not integer")?;
                refuse(below(x1015, 1), at1016, "below 1")?;
            }
            "status" => {
                check_operation_status(x1015, at1016)?;
            }
            "phase" => {
                check_operation_phase(x1015, at1016)?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x1015, at1016).is_ok())
                    + usize::from(x1015.is_null());
                refuse(
                    matched != 1,
                    at1016,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x1015, at1016).is_ok())
                    + usize::from(x1015.is_null());
                refuse(
                    matched != 1,
                    at1016,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x1015.is_array()), at1016, "not array")?;
                for (i, x1017) in x1015.as_array().into_iter().flatten().enumerate() {
                    let at1018 = &At::Index(at1016, i);
                    check_internal_operation_child(x1017, at1018)?;
                }
            }
            "result" => {
                refuse(
                    !(x1015.is_object() || x1015.is_null()),
                    at1016,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x1015, at1016).is_ok())
                    + usize::from(x1015.is_null());
                refuse(
                    matched != 1,
                    at1016,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1016.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k1019, x1020) in v.as_object().into_iter().flatten() {
        let at1021 = &At::Key(at, k1019);
        match k1019.as_str() {
            "copies" => {
                refuse(!(x1020.is_array()), at1021, "not array")?;
                for (i, x1022) in x1020.as_array().into_iter().flatten().enumerate() {
                    let at1023 = &At::Index(at1021, i);
                    check_origin_copies_answer_copies_item(x1022, at1023)?;
                }
            }
            _ => {
                return at1021.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer_copies_item(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    for (k1024, x1025) in v.as_object().into_iter().flatten() {
        let at1026 = &At::Key(at, k1024);
        match k1024.as_str() {
            "name" => {
                refuse(!(x1025.is_string()), at1026, "not string")?;
            }
            "copy" => {
                refuse(
                    !(x1025.is_string() || x1025.is_null()),
                    at1026,
                    "not string or null",
                )?;
            }
            _ => {
                return at1026.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k1027, x1028) in v.as_object().into_iter().flatten() {
        let at1029 = &At::Key(at, k1027);
        match k1027.as_str() {
            "names" => {
                refuse(!(x1028.is_array()), at1029, "not array")?;
                refuse(items_below(x1028, 1), at1029, "fewer than 1 items")?;
                refuse(items_above(x1028, 4096), at1029, "more than 4096 items")?;
                refuse(!unique(x1028), at1029, "items repeat")?;
                for (i, x1030) in x1028.as_array().into_iter().flatten().enumerate() {
                    let at1031 = &At::Index(at1029, i);
                    refuse(!(x1030.is_string()), at1031, "not string")?;
                    refuse(chars_below(x1030, 1), at1031, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at1029.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copy_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 256), at, "longer than 256 characters")?;
    refuse(!fits(&RE_17, v), at, "does not match ^(objects|roots)/")?;
    Ok(())
}

fn check_origin_copy_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k1032, x1033) in v.as_object().into_iter().flatten() {
        let at1034 = &At::Key(at, k1032);
        match k1032.as_str() {
            "keys" => {
                refuse(!(x1033.is_array()), at1034, "not array")?;
                for (i, x1035) in x1033.as_array().into_iter().flatten().enumerate() {
                    let at1036 = &At::Index(at1034, i);
                    check_origin_copy_key(x1035, at1036)?;
                }
            }
            "next" => {
                let matched = usize::from(check_origin_copy_key(x1033, at1034).is_ok())
                    + usize::from(x1033.is_null());
                refuse(
                    matched != 1,
                    at1034,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1034.fail("unknown field");
            }
        }
    }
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

fn check_origin_missing_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "lost"), at, "missing field lost")?;
    for (k1037, x1038) in v.as_object().into_iter().flatten() {
        let at1039 = &At::Key(at, k1037);
        match k1037.as_str() {
            "lost" => {
                refuse(!(is_integer(x1038)), at1039, "not integer")?;
                refuse(below(x1038, 0), at1039, "below 0")?;
            }
            _ => {
                return at1039.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_missing_copies(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k1040, x1041) in v.as_object().into_iter().flatten() {
        let at1042 = &At::Key(at, k1040);
        match k1040.as_str() {
            "keys" => {
                refuse(!(x1041.is_array()), at1042, "not array")?;
                refuse(items_below(x1041, 1), at1042, "fewer than 1 items")?;
                refuse(items_above(x1041, 256), at1042, "more than 256 items")?;
                refuse(!unique(x1041), at1042, "items repeat")?;
                for (i, x1043) in x1041.as_array().into_iter().flatten().enumerate() {
                    let at1044 = &At::Index(at1042, i);
                    check_origin_copy_key(x1043, at1044)?;
                }
            }
            _ => {
                return at1042.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_object_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_18, v),
        at,
        "does not match ^(blobs/(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})|roots/sha256:[0-9a-f]{64})$",
    )?;
    Ok(())
}

fn check_origin_object_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_19, v),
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
    for (k1045, x1046) in v.as_object().into_iter().flatten() {
        let at1047 = &At::Key(at, k1045);
        match k1045.as_str() {
            "root" => {
                check_blob_digest(x1046, at1047)?;
            }
            "holders" => {
                refuse(!(x1046.is_array()), at1047, "not array")?;
                refuse(items_below(x1046, 1), at1047, "fewer than 1 items")?;
                refuse(items_above(x1046, 16), at1047, "more than 16 items")?;
                refuse(!unique(x1046), at1047, "items repeat")?;
                for (i, x1048) in x1046.as_array().into_iter().flatten().enumerate() {
                    let at1049 = &At::Index(at1047, i);
                    check_node_instance_key(x1048, at1049)?;
                }
            }
            _ => {
                return at1047.fail("unknown field");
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
    for (k1050, x1051) in v.as_object().into_iter().flatten() {
        let at1052 = &At::Key(at, k1050);
        match k1050.as_str() {
            "instance" => {
                check_node_instance_key(x1051, at1052)?;
            }
            "endpoint_id" => {
                refuse(!(x1051.is_string()), at1052, "not string")?;
                refuse(chars_below(x1051, 1), at1052, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1051, 256),
                    at1052,
                    "longer than 256 characters",
                )?;
            }
            "direct_addresses" => {
                refuse(!(x1051.is_array()), at1052, "not array")?;
                refuse(items_above(x1051, 32), at1052, "more than 32 items")?;
                for (i, x1053) in x1051.as_array().into_iter().flatten().enumerate() {
                    let at1054 = &At::Index(at1052, i);
                    refuse(!(x1053.is_string()), at1054, "not string")?;
                }
            }
            _ => {
                return at1052.fail("unknown field");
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
    for (k1055, x1056) in v.as_object().into_iter().flatten() {
        let at1057 = &At::Key(at, k1055);
        match k1055.as_str() {
            "kind" => {
                refuse(!(x1056.is_string()), at1057, "not string")?;
                refuse(
                    !(matches!(x1056.as_str(), Some("pending"))),
                    at1057,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1056, at1057)?;
            }
            "tenancy" => {
                check_tenancy(x1056, at1057)?;
            }
            "operation_id" => {
                check_operation_id(x1056, at1057)?;
            }
            _ => {
                return at1057.fail("unknown field");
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
    for (k1058, x1059) in v.as_object().into_iter().flatten() {
        let at1060 = &At::Key(at, k1058);
        match k1058.as_str() {
            "artifact_id" => {
                check_artifact_id(x1059, at1060)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1059, at1060)?;
            }
            "source" => {
                check_node_instance_key(x1059, at1060)?;
            }
            "resume_mode" => {
                check_resume_mode(x1059, at1060)?;
            }
            "operation_id" => {
                check_operation_id(x1059, at1060)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1059)), at1060, "not integer")?;
            }
            "assigned_at" => {
                refuse(!(is_integer(x1059)), at1060, "not integer")?;
            }
            "resume_wanted" => {
                refuse(!(x1059.is_boolean()), at1060, "not boolean")?;
            }
            _ => {
                return at1060.fail("unknown field");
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
    for (k1061, x1062) in v.as_object().into_iter().flatten() {
        let at1063 = &At::Key(at, k1061);
        match k1061.as_str() {
            "role" => {
                check_published_image_role(x1062, at1063)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1062, at1063)?;
            }
            "filesystem" => {
                check_template_filesystem(x1062, at1063)?;
            }
            "object_compression" => {
                let matched = usize::from(check_object_compression(x1062, at1063).is_ok())
                    + usize::from(x1062.is_null());
                refuse(
                    matched != 1,
                    at1063,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1063.fail("unknown field");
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
    for (k1064, x1065) in v.as_object().into_iter().flatten() {
        let at1066 = &At::Key(at, k1064);
        match k1064.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x1065, at1066)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x1065, at1066)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1065)), at1066, "not integer")?;
                refuse(below(x1065, 1), at1066, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1065)), at1066, "not integer")?;
                refuse(below(x1065, 128), at1066, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1065, at1066)?;
            }
            _ => {
                return at1066.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k1067, x1068) in v.as_object().into_iter().flatten() {
        let at1069 = &At::Key(at, k1067);
        match k1067.as_str() {
            "digest" => {
                check_node_image_digest(x1068, at1069)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1068)), at1069, "not integer")?;
                refuse(below(x1068, 1), at1069, "below 1")?;
            }
            "copy" => {
                refuse(!(x1068.is_string()), at1069, "not string")?;
                refuse(!fits(&RE_4, x1068), at1069, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1069.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    for (k1070, x1071) in v.as_object().into_iter().flatten() {
        let at1072 = &At::Key(at, k1070);
        match k1070.as_str() {
            "toolkits" => {
                refuse(!(x1071.is_array()), at1072, "not array")?;
                for (i, x1073) in x1071.as_array().into_iter().flatten().enumerate() {
                    let at1074 = &At::Index(at1072, i);
                    check_pushed_toolkit(x1073, at1074)?;
                }
            }
            _ => {
                return at1072.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_qualified_remote_memory_backends(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 1), at, "more than 1 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1075) in v.as_array().into_iter().flatten().enumerate() {
        let at1076 = &At::Index(at, i);
        check_remote_memory_backend(x1075, at1076)?;
    }
    Ok(())
}

fn check_qualified_rootfs_realizations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 2), at, "more than 2 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1077) in v.as_array().into_iter().flatten().enumerate() {
        let at1078 = &At::Index(at, i);
        check_rootfs_realization(x1077, at1078)?;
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
    for (k1079, x1080) in v.as_object().into_iter().flatten() {
        let at1081 = &At::Key(at, k1079);
        match k1079.as_str() {
            "publication_root" => {
                refuse(!(x1080.is_boolean()), at1081, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1080.is_boolean()), at1081, "not boolean")?;
            }
            "manifest_digest" => {
                refuse(!(x1080.is_string()), at1081, "not string")?;
                refuse(!fits(&RE_1, x1080), at1081, "does not match ^[0-9a-f]{64}$")?;
            }
            "providers" => {
                refuse(!(x1080.is_array()), at1081, "not array")?;
                refuse(items_above(x1080, 8), at1081, "more than 8 items")?;
                for (i, x1082) in x1080.as_array().into_iter().flatten().enumerate() {
                    let at1083 = &At::Index(at1081, i);
                    check_range_provider_hint(x1082, at1083)?;
                }
            }
            "partial" => {
                refuse(!(x1080.is_boolean()), at1081, "not boolean")?;
                refuse(!(x1080.as_bool() == Some(true)), at1081, "not true")?;
            }
            _ => {
                return at1081.fail("unknown field");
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
    for (k1084, x1085) in v.as_object().into_iter().flatten() {
        let at1086 = &At::Key(at, k1084);
        match k1084.as_str() {
            "publication_root" => {
                refuse(!(x1085.is_boolean()), at1086, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1085.is_boolean()), at1086, "not boolean")?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x1085, at1086).is_ok())
                    + usize::from(x1085.is_null());
                refuse(
                    matched != 1,
                    at1086,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                refuse(!(x1085.is_string()), at1086, "not string")?;
                refuse(!fits(&RE_1, x1085), at1086, "does not match ^[0-9a-f]{64}$")?;
            }
            "tenant_id" => {
                let matched = usize::from(check_tenant_id(x1085, at1086).is_ok())
                    + usize::from(x1085.is_null());
                refuse(
                    matched != 1,
                    at1086,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "blob" => {
                refuse(!(x1085.is_string()), at1086, "not string")?;
                refuse(chars_below(x1085, 1), at1086, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1085, 240),
                    at1086,
                    "longer than 240 characters",
                )?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x1085, at1086).is_ok())
                    + usize::from(x1085.is_null());
                refuse(
                    matched != 1,
                    at1086,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1086.fail("unknown field");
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
    for (k1087, x1088) in v.as_object().into_iter().flatten() {
        let at1089 = &At::Key(at, k1087);
        match k1087.as_str() {
            "consumer_endpoint" => {
                refuse(!(x1088.is_string()), at1089, "not string")?;
                refuse(chars_below(x1088, 1), at1089, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1088, 256),
                    at1089,
                    "longer than 256 characters",
                )?;
            }
            "member_cursor" => {
                refuse(
                    !(x1088.is_string() || x1088.is_null()),
                    at1089,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1088, 256),
                    at1089,
                    "longer than 256 characters",
                )?;
            }
            "members_generation" => {
                refuse(
                    !(x1088.is_string() || x1088.is_null()),
                    at1089,
                    "not string or null",
                )?;
                refuse(chars_above(x1088, 64), at1089, "longer than 64 characters")?;
            }
            "interests" => {
                refuse(!(x1088.is_array()), at1089, "not array")?;
                refuse(items_above(x1088, 64), at1089, "more than 64 items")?;
                for (i, x1090) in x1088.as_array().into_iter().flatten().enumerate() {
                    let at1091 = &At::Index(at1089, i);
                    check_range_discovery_interest(x1090, at1091)?;
                }
            }
            _ => {
                return at1089.fail("unknown field");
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
    for (k1092, x1093) in v.as_object().into_iter().flatten() {
        let at1094 = &At::Key(at, k1092);
        match k1092.as_str() {
            "members_generation" => {
                refuse(!(x1093.is_string()), at1094, "not string")?;
                refuse(chars_below(x1093, 1), at1094, "shorter than 1 characters")?;
                refuse(chars_above(x1093, 64), at1094, "longer than 64 characters")?;
            }
            "members_expire_at_unix_seconds" => {
                refuse(!(is_integer(x1093)), at1094, "not integer")?;
                refuse(below(x1093, 0), at1094, "below 0")?;
            }
            "members" => {
                refuse(!(x1093.is_array()), at1094, "not array")?;
                refuse(items_above(x1093, 256), at1094, "more than 256 items")?;
                for (i, x1095) in x1093.as_array().into_iter().flatten().enumerate() {
                    let at1096 = &At::Index(at1094, i);
                    check_range_peer_member(x1095, at1096)?;
                }
            }
            "next_member_cursor" => {
                refuse(
                    !(x1093.is_string() || x1093.is_null()),
                    at1094,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1093, 256),
                    at1094,
                    "longer than 256 characters",
                )?;
            }
            "interests" => {
                refuse(!(x1093.is_array()), at1094, "not array")?;
                refuse(items_above(x1093, 64), at1094, "more than 64 items")?;
                for (i, x1097) in x1093.as_array().into_iter().flatten().enumerate() {
                    let at1098 = &At::Index(at1094, i);
                    check_range_discovery_coverage(x1097, at1098)?;
                }
            }
            _ => {
                return at1094.fail("unknown field");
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
    for (k1099, x1100) in v.as_object().into_iter().flatten() {
        let at1101 = &At::Key(at, k1099);
        match k1099.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1100, at1101)?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1100)), at1101, "not integer")?;
                refuse(below(x1100, 0), at1101, "below 0")?;
            }
            _ => {
                return at1101.fail("unknown field");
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
    for (k1102, x1103) in v.as_object().into_iter().flatten() {
        let at1104 = &At::Key(at, k1102);
        match k1102.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1103, at1104)?;
            }
            "direct_addresses" => {
                refuse(!(x1103.is_array()), at1104, "not array")?;
                refuse(items_above(x1103, 32), at1104, "more than 32 items")?;
                for (i, x1105) in x1103.as_array().into_iter().flatten().enumerate() {
                    let at1106 = &At::Index(at1104, i);
                    refuse(!(x1105.is_string()), at1106, "not string")?;
                }
            }
            "generation" => {
                refuse(!(x1103.is_string()), at1104, "not string")?;
                refuse(
                    !fits(&RE_20, x1103),
                    at1104,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "sequence" => {
                refuse(!(x1103.is_string()), at1104, "not string")?;
                refuse(
                    !fits(&RE_20, x1103),
                    at1104,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "available_read_permits" => {
                refuse(!(is_integer(x1103)), at1104, "not integer")?;
                refuse(below(x1103, 0), at1104, "below 0")?;
            }
            "available_buffer_bytes" => {
                refuse(!(is_integer(x1103)), at1104, "not integer")?;
                refuse(below(x1103, 0), at1104, "below 0")?;
            }
            "expires_at_unix_seconds" => {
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
    for (k1107, x1108) in v.as_object().into_iter().flatten() {
        let at1109 = &At::Key(at, k1107);
        match k1107.as_str() {
            "artifact_id" => {
                check_artifact_id(x1108, at1109)?;
            }
            "kind" => {
                check_artifact_kind(x1108, at1109)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1108, at1109)?;
            }
            "tenant_id" => {
                check_tenant_id(x1108, at1109)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1108.is_string()), at1109, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1108.is_string()), at1109, "not string")?;
                refuse(chars_below(x1108, 1), at1109, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1108, at1109)?;
            }
            "agent_wire" => {
                check_agent_wire(x1108, at1109)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1108, at1109).is_ok())
                    + usize::from(x1108.is_null());
                refuse(
                    matched != 1,
                    at1109,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1108, at1109)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x1108) || x1108.is_null()),
                    at1109,
                    "not integer or null",
                )?;
                refuse(below(x1108, 1), at1109, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x1108) || x1108.is_null()),
                    at1109,
                    "not integer or null",
                )?;
                refuse(below(x1108, 1), at1109, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x1108) || x1108.is_null()),
                    at1109,
                    "not integer or null",
                )?;
                refuse(below(x1108, 1), at1109, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1108)), at1109, "not integer")?;
                refuse(below(x1108, 1), at1109, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1108.is_string()), at1109, "not string")?;
            }
            "object_access_expires_at" => {
                refuse(!(is_integer(x1108)), at1109, "not integer")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1108, at1109).is_ok())
                    + usize::from(x1108.is_null());
                refuse(
                    matched != 1,
                    at1109,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1108, at1109).is_ok())
                    + usize::from(x1108.is_null());
                refuse(
                    matched != 1,
                    at1109,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holders" => {
                refuse(!(x1108.is_array()), at1109, "not array")?;
                refuse(items_above(x1108, 8), at1109, "more than 8 items")?;
                for (i, x1110) in x1108.as_array().into_iter().flatten().enumerate() {
                    let at1111 = &At::Index(at1109, i);
                    check_peer_holder(x1110, at1111)?;
                }
            }
            _ => {
                return at1109.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_reap_lease(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cell_id"), at, "missing field cell_id")?;
    refuse(missing(v, "granted"), at, "missing field granted")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "lease_until"), at, "missing field lease_until")?;
    refuse(
        missing(v, "observer_resumed_at"),
        at,
        "missing field observer_resumed_at",
    )?;
    for (k1112, x1113) in v.as_object().into_iter().flatten() {
        let at1114 = &At::Key(at, k1112);
        match k1112.as_str() {
            "cell_id" => {
                refuse(!(x1113.is_string()), at1114, "not string")?;
            }
            "granted" => {
                refuse(!(x1113.is_boolean()), at1114, "not boolean")?;
            }
            "holder" => {
                refuse(!(x1113.is_string()), at1114, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1113)), at1114, "not integer")?;
                refuse(below(x1113, 1), at1114, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1113)), at1114, "not integer")?;
            }
            "observer_resumed_at" => {
                refuse(!(is_integer(x1113)), at1114, "not integer")?;
            }
            _ => {
                return at1114.fail("unknown field");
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
    for (k1115, x1116) in v.as_object().into_iter().flatten() {
        let at1117 = &At::Key(at, k1115);
        match k1115.as_str() {
            "holder" => {
                refuse(!(x1116.is_string()), at1117, "not string")?;
            }
            "lease_ttl_secs" => {
                refuse(!(is_integer(x1116)), at1117, "not integer")?;
                refuse(below(x1116, 1), at1117, "below 1")?;
                refuse(above(x1116, 300), at1117, "above 300")?;
            }
            "release" => {
                refuse(!(x1116.is_boolean()), at1117, "not boolean")?;
            }
            _ => {
                return at1117.fail("unknown field");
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
    for (k1118, x1119) in v.as_object().into_iter().flatten() {
        let at1120 = &At::Key(at, k1118);
        match k1118.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1119, at1120)?;
            }
            "tenancy" => {
                check_tenancy(x1119, at1120)?;
            }
            "operation_id" => {
                check_operation_id(x1119, at1120)?;
            }
            _ => {
                return at1120.fail("unknown field");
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
    for (k1121, x1122) in v.as_object().into_iter().flatten() {
        let at1123 = &At::Key(at, k1121);
        match k1121.as_str() {
            "artifact_id" => {
                check_artifact_id(x1122, at1123)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1122, at1123)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1122.is_string()), at1123, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1122.is_string()), at1123, "not string")?;
                refuse(chars_below(x1122, 1), at1123, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1122, at1123)?;
            }
            "agent_wire" => {
                check_agent_wire(x1122, at1123)?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1122, at1123)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1122)), at1123, "not integer")?;
                refuse(below(x1122, 1), at1123, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1122)), at1123, "not integer")?;
                refuse(below(x1122, 1), at1123, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1122)), at1123, "not integer")?;
                refuse(below(x1122, 1), at1123, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1122)), at1123, "not integer")?;
                refuse(below(x1122, 1), at1123, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1122.is_string()), at1123, "not string")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1122, at1123).is_ok())
                    + usize::from(x1122.is_null());
                refuse(
                    matched != 1,
                    at1123,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1122, at1123).is_ok())
                    + usize::from(x1122.is_null());
                refuse(
                    matched != 1,
                    at1123,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1123.fail("unknown field");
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
    for (k1124, x1125) in v.as_object().into_iter().flatten() {
        let at1126 = &At::Key(at, k1124);
        match k1124.as_str() {
            "runtime" => {
                check_template_runtime(x1125, at1126)?;
            }
            "artifact_id" => {
                check_artifact_id(x1125, at1126)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1125, at1126)?;
            }
            "origin" => {
                refuse(!(x1125.is_string()), at1126, "not string")?;
                refuse(chars_below(x1125, 1), at1126, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1125, 128),
                    at1126,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1125.is_string()), at1126, "not string")?;
                refuse(chars_below(x1125, 1), at1126, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1125.is_array()), at1126, "not array")?;
                refuse(items_above(x1125, 4096), at1126, "more than 4096 items")?;
                for (i, x1127) in x1125.as_array().into_iter().flatten().enumerate() {
                    let at1128 = &At::Index(at1126, i);
                    check_object_copy_ref(x1127, at1128)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1125.is_array()), at1126, "not array")?;
                refuse(items_above(x1125, 5), at1126, "more than 5 items")?;
                for (i, x1129) in x1125.as_array().into_iter().flatten().enumerate() {
                    let at1130 = &At::Index(at1126, i);
                    refuse(!(x1129.is_object()), at1130, "not object")?;
                }
            }
            "backend" => {
                check_node_backend(x1125, at1126)?;
            }
            "startups" => {
                refuse(!(x1125.is_array()), at1126, "not array")?;
                refuse(items_above(x1125, 8), at1126, "more than 8 items")?;
                for (i, x1131) in x1125.as_array().into_iter().flatten().enumerate() {
                    let at1132 = &At::Index(at1126, i);
                    check_registered_startup_ref(x1131, at1132)?;
                }
            }
            "level" => {
                check_distribution_level(x1125, at1126)?;
            }
            "flat_disk" => {
                refuse(!(x1125.is_boolean()), at1126, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1125.is_boolean()), at1126, "not boolean")?;
            }
            "tools" => {
                check_tools_image(x1125, at1126)?;
            }
            "kernel" => {
                check_tools_kernel(x1125, at1126)?;
            }
            "mount_slots" => {
                refuse(!(x1125.is_array()), at1126, "not array")?;
                refuse(items_above(x1125, 16), at1126, "more than 16 items")?;
                for (i, x1133) in x1125.as_array().into_iter().flatten().enumerate() {
                    let at1134 = &At::Index(at1126, i);
                    check_template_mount_slot(x1133, at1134)?;
                }
            }
            _ => {
                return at1126.fail("unknown field");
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
    for (i, x1135) in v.as_array().into_iter().flatten().enumerate() {
        let at1136 = &At::Index(at, i);
        check_remote_memory_backend(x1135, at1136)?;
    }
    Ok(())
}

fn check_replica_commit_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1137, x1138) in v.as_object().into_iter().flatten() {
        let at1139 = &At::Key(at, k1137);
        match k1137.as_str() {
            "outcome" => {
                check_replica_commit_outcome(x1138, at1139)?;
            }
            "stale" => {
                refuse(!(x1138.is_array()), at1139, "not array")?;
                refuse(items_above(x1138, 4096), at1139, "more than 4096 items")?;
                for (i, x1140) in x1138.as_array().into_iter().flatten().enumerate() {
                    let at1141 = &At::Index(at1139, i);
                    check_origin_object_name(x1140, at1141)?;
                }
            }
            _ => {
                return at1139.fail("unknown field");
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
    for (k1142, x1143) in v.as_object().into_iter().flatten() {
        let at1144 = &At::Key(at, k1142);
        match k1142.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1143, at1144)?;
            }
            "tenancy" => {
                check_tenancy(x1143, at1144)?;
            }
            "round" => {
                refuse(!(is_integer(x1143)), at1144, "not integer")?;
                refuse(below(x1143, 1), at1144, "below 1")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x1143, at1144)?;
            }
            "artifact" => {
                check_archive_artifact(x1143, at1144)?;
            }
            "resume_mode" => {
                check_resume_mode(x1143, at1144)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x1143, at1144)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x1143)), at1144, "not integer")?;
            }
            _ => {
                return at1144.fail("unknown field");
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
    for (k1145, x1146) in v.as_object().into_iter().flatten() {
        let at1147 = &At::Key(at, k1145);
        match k1145.as_str() {
            "outcome" => {
                check_replica_release_outcome(x1146, at1147)?;
            }
            _ => {
                return at1147.fail("unknown field");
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
    for (k1148, x1149) in v.as_object().into_iter().flatten() {
        let at1150 = &At::Key(at, k1148);
        match k1148.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1149, at1150)?;
            }
            "tenancy" => {
                check_tenancy(x1149, at1150)?;
            }
            _ => {
                return at1150.fail("unknown field");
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
    for (k1151, x1152) in v.as_object().into_iter().flatten() {
        let at1153 = &At::Key(at, k1151);
        match k1151.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1152)), at1153, "not integer")?;
                refuse(below(x1152, 1), at1153, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1152)), at1153, "not integer")?;
                refuse(below(x1152, 1), at1153, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1152)), at1153, "not integer")?;
                refuse(below(x1152, 1), at1153, "below 1")?;
            }
            _ => {
                return at1153.fail("unknown field");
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
    for (k1154, x1155) in v.as_object().into_iter().flatten() {
        let at1156 = &At::Key(at, k1154);
        match k1154.as_str() {
            "operation_id" => {
                refuse(!(x1155.is_string()), at1156, "not string")?;
                refuse(!fits(&RE_4, x1155), at1156, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1155.is_string()), at1156, "not string")?;
                refuse(!fits(&RE_4, x1155), at1156, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1155)), at1156, "not integer")?;
                refuse(below(x1155, 0), at1156, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x1155)), at1156, "not integer")?;
                refuse(below(x1155, 0), at1156, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1155)), at1156, "not integer")?;
                refuse(below(x1155, 100), at1156, "below 100")?;
                refuse(above(x1155, 1860000), at1156, "above 1860000")?;
            }
            _ => {
                return at1156.fail("unknown field");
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
    for (k1157, x1158) in v.as_object().into_iter().flatten() {
        let at1159 = &At::Key(at, k1157);
        match k1157.as_str() {
            "family" => {
                refuse(!(x1158.is_string()), at1159, "not string")?;
                refuse(chars_below(x1158, 1), at1159, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1158, 512),
                    at1159,
                    "longer than 512 characters",
                )?;
            }
            "revision" => {
                refuse(!(is_integer(x1158)), at1159, "not integer")?;
                refuse(below(x1158, 0), at1159, "below 0")?;
            }
            "virt" => {
                check_virt(x1158, at1159)?;
            }
            _ => {
                return at1159.fail("unknown field");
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
    for (k1160, x1161) in v.as_object().into_iter().flatten() {
        let at1162 = &At::Key(at, k1160);
        match k1160.as_str() {
            "command" => {
                refuse(!(x1161.is_string()), at1162, "not string")?;
                refuse(
                    !(matches!(x1161.as_str(), Some("resume"))),
                    at1162,
                    "not a value of the enumeration",
                )?;
            }
            "expect_artifact_id" => {
                check_artifact_id(x1161, at1162)?;
            }
            "expect_tenancy" => {
                check_tenancy(x1161, at1162)?;
            }
            "target" => {
                check_node_instance_key(x1161, at1162)?;
            }
            "operation_id" => {
                check_operation_id(x1161, at1162)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1161)), at1162, "not integer")?;
            }
            "replica_of" => {
                check_node_instance_key(x1161, at1162)?;
            }
            _ => {
                return at1162.fail("unknown field");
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

fn check_retired_incarnations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "incarnations"), at, "missing field incarnations")?;
    for (k1163, x1164) in v.as_object().into_iter().flatten() {
        let at1165 = &At::Key(at, k1163);
        match k1163.as_str() {
            "incarnations" => {
                refuse(!(x1164.is_array()), at1165, "not array")?;
                refuse(items_above(x1164, 256), at1165, "more than 256 items")?;
                for (i, x1166) in x1164.as_array().into_iter().flatten().enumerate() {
                    let at1167 = &At::Index(at1165, i);
                    check_node_instance_key(x1166, at1167)?;
                }
            }
            _ => {
                return at1165.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_retired_runs_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cell_id"), at, "missing field cell_id")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    for (k1168, x1169) in v.as_object().into_iter().flatten() {
        let at1170 = &At::Key(at, k1168);
        match k1168.as_str() {
            "cell_id" => {
                refuse(!(x1169.is_string()), at1170, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1169)), at1170, "not integer")?;
                refuse(below(x1169, 1), at1170, "below 1")?;
            }
            "after" => {
                check_sandbox_id(x1169, at1170)?;
            }
            _ => {
                return at1170.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_retired_runs_settled(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "ended"), at, "missing field ended")?;
    refuse(missing(v, "waiting"), at, "missing field waiting")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    refuse(missing(v, "settled"), at, "missing field settled")?;
    for (k1171, x1172) in v.as_object().into_iter().flatten() {
        let at1173 = &At::Key(at, k1171);
        match k1171.as_str() {
            "ended" => {
                refuse(!(is_integer(x1172)), at1173, "not integer")?;
                refuse(below(x1172, 0), at1173, "below 0")?;
            }
            "waiting" => {
                refuse(!(is_integer(x1172)), at1173, "not integer")?;
                refuse(below(x1172, 0), at1173, "below 0")?;
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x1172, at1173).is_ok())
                    + usize::from(x1172.is_null());
                refuse(
                    matched != 1,
                    at1173,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "settled" => {
                refuse(!(x1172.is_boolean()), at1173, "not boolean")?;
            }
            _ => {
                return at1173.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_revert_anchor_command(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "command"), at, "missing field command")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k1174, x1175) in v.as_object().into_iter().flatten() {
        let at1176 = &At::Key(at, k1174);
        match k1174.as_str() {
            "command" => {
                refuse(!(x1175.is_string()), at1176, "not string")?;
                refuse(
                    !(matches!(x1175.as_str(), Some("revert"))),
                    at1176,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1175, at1176)?;
            }
            "tenancy" => {
                check_tenancy(x1175, at1176)?;
            }
            "operation_id" => {
                check_operation_id(x1175, at1176)?;
            }
            _ => {
                return at1176.fail("unknown field");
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
    for (k1177, x1178) in v.as_object().into_iter().flatten() {
        let at1179 = &At::Key(at, k1177);
        match k1177.as_str() {
            "layers" => {
                refuse(!(is_integer(x1178)), at1179, "not integer")?;
                refuse(below(x1178, 0), at1179, "below 0")?;
            }
            "image" => {
                check_blob_digest(x1178, at1179)?;
            }
            "image_size" => {
                refuse(!(is_integer(x1178)), at1179, "not integer")?;
                refuse(below(x1178, 1), at1179, "below 1")?;
            }
            _ => {
                return at1179.fail("unknown field");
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
    for (k1180, x1181) in v.as_object().into_iter().flatten() {
        let at1182 = &At::Key(at, k1180);
        match k1180.as_str() {
            "document_digest" => {
                check_manifest_digest(x1181, at1182)?;
            }
            _ => {
                return at1182.fail("unknown field");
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
    for (i, x1183) in v.as_array().into_iter().flatten().enumerate() {
        let at1184 = &At::Index(at, i);
        check_rootfs_realization(x1183, at1184)?;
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
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k1185, x1186) in v.as_object().into_iter().flatten() {
        let at1187 = &At::Key(at, k1185);
        match k1185.as_str() {
            "anchors" => {
                refuse(!(x1186.is_array()), at1187, "not array")?;
                for (i, x1188) in x1186.as_array().into_iter().flatten().enumerate() {
                    let at1189 = &At::Index(at1187, i);
                    check_sandbox_anchor(x1188, at1189)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x1186, at1187).is_ok())
                    + usize::from(x1186.is_null());
                refuse(
                    matched != 1,
                    at1187,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1187.fail("unknown field");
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
    for (k1190, x1191) in v.as_object().into_iter().flatten() {
        let at1192 = &At::Key(at, k1190);
        match k1190.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1191, at1192)?;
            }
            "samples" => {
                refuse(!(x1191.is_array()), at1192, "not array")?;
                for (i, x1193) in x1191.as_array().into_iter().flatten().enumerate() {
                    let at1194 = &At::Index(at1192, i);
                    check_sandbox_diagnostics_sample(x1193, at1194)?;
                }
            }
            "truncated" => {
                refuse(!(x1191.is_boolean()), at1192, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x1191.is_array()), at1192, "not array")?;
                for (i, x1195) in x1191.as_array().into_iter().flatten().enumerate() {
                    let at1196 = &At::Index(at1192, i);
                    check_sandbox_sentry_report(x1195, at1196)?;
                }
            }
            _ => {
                return at1192.fail("unknown field");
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
    for (k1197, x1198) in v.as_object().into_iter().flatten() {
        let at1199 = &At::Key(at, k1197);
        match k1197.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1198)), at1199, "not integer")?;
                refuse(below(x1198, 1), at1199, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1198)), at1199, "not integer")?;
                refuse(below(x1198, 1), at1199, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1198)), at1199, "not integer")?;
                refuse(below(x1198, 1), at1199, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x1198, at1199)?;
            }
            "template_ref" => {
                refuse(!(x1198.is_string()), at1199, "not string")?;
            }
            _ => {
                return at1199.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k1200, x1201) in v.as_object().into_iter().flatten() {
        let at1202 = &At::Key(at, k1200);
        match k1200.as_str() {
            "enabled" => {
                refuse(!(x1201.is_boolean()), at1202, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x1201)), at1202, "not integer")?;
                refuse(below(x1201, 1), at1202, "below 1")?;
                refuse(above(x1201, 60), at1202, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x1201)), at1202, "not integer")?;
                refuse(below(x1201, 1), at1202, "below 1")?;
                refuse(above(x1201, 32), at1202, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x1201)), at1202, "not integer")?;
                refuse(below(x1201, 0), at1202, "below 0")?;
                refuse(above(x1201, 100), at1202, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x1201.is_boolean()), at1202, "not boolean")?;
            }
            _ => {
                return at1202.fail("unknown field");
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
    for (k1203, x1204) in v.as_object().into_iter().flatten() {
        let at1205 = &At::Key(at, k1203);
        match k1203.as_str() {
            "execution_id" => {
                refuse(!(x1204.is_string()), at1205, "not string")?;
                refuse(!fits(&RE_4, x1204), at1205, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1204)), at1205, "not integer")?;
                refuse(below(x1204, 0), at1205, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x1204, at1205)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x1204, at1205)?;
            }
            _ => {
                return at1205.fail("unknown field");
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
    for (k1206, x1207) in v.as_object().into_iter().flatten() {
        let at1208 = &At::Key(at, k1206);
        match k1206.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x1207)), at1208, "not integer")?;
                refuse(below(x1207, 0), at1208, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x1207.is_number()), at1208, "not number")?;
                refuse(below(x1207, 0), at1208, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x1207)), at1208, "not integer")?;
                refuse(below(x1207, 0), at1208, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x1207)), at1208, "not integer")?;
                refuse(below(x1207, 0), at1208, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x1207)), at1208, "not integer")?;
                refuse(below(x1207, 0), at1208, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x1207)), at1208, "not integer")?;
                refuse(below(x1207, 0), at1208, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x1207)), at1208, "not integer")?;
                refuse(below(x1207, 0), at1208, "below 0")?;
            }
            _ => {
                return at1208.fail("unknown field");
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
    for (k1209, x1210) in v.as_object().into_iter().flatten() {
        let at1211 = &At::Key(at, k1209);
        match k1209.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x1210)), at1211, "not integer")?;
                refuse(below(x1210, 0), at1211, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x1210)), at1211, "not integer")?;
                refuse(below(x1210, 0), at1211, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x1210)), at1211, "not integer")?;
                refuse(below(x1210, 0), at1211, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x1210)), at1211, "not integer")?;
                refuse(below(x1210, 0), at1211, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x1210)), at1211, "not integer")?;
                refuse(below(x1210, 0), at1211, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x1210)), at1211, "not integer")?;
                refuse(below(x1210, 0), at1211, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x1210.is_array()), at1211, "not array")?;
                refuse(items_above(x1210, 32), at1211, "more than 32 items")?;
                for (i, x1212) in x1210.as_array().into_iter().flatten().enumerate() {
                    let at1213 = &At::Index(at1211, i);
                    check_guest_oom_kill(x1212, at1213)?;
                }
            }
            "supervised" => {
                refuse(!(x1210.is_array()), at1211, "not array")?;
                refuse(items_above(x1210, 32), at1211, "more than 32 items")?;
                for (i, x1214) in x1210.as_array().into_iter().flatten().enumerate() {
                    let at1215 = &At::Index(at1211, i);
                    check_guest_supervised_command(x1214, at1215)?;
                }
            }
            "hooks" => {
                refuse(!(x1210.is_array()), at1211, "not array")?;
                refuse(items_above(x1210, 2), at1211, "more than 2 items")?;
                for (i, x1216) in x1210.as_array().into_iter().flatten().enumerate() {
                    let at1217 = &At::Index(at1211, i);
                    check_guest_hook_run(x1216, at1217)?;
                }
            }
            _ => {
                return at1211.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k1218, x1219) in v.as_object().into_iter().flatten() {
        let at1220 = &At::Key(at, k1218);
        match k1218.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x1219)), at1220, "not integer")?;
                refuse(below(x1219, 0), at1220, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x1219)), at1220, "not integer")?;
                refuse(below(x1219, 0), at1220, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x1219)), at1220, "not integer")?;
                refuse(below(x1219, 0), at1220, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x1219)), at1220, "not integer")?;
                refuse(below(x1219, 0), at1220, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x1219)), at1220, "not integer")?;
                refuse(below(x1219, 0), at1220, "below 0")?;
            }
            _ => {
                return at1220.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_21, v),
        at,
        "does not match ^ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}$",
    )?;
    Ok(())
}

fn check_sandbox_limits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1221, x1222) in v.as_object().into_iter().flatten() {
        let at1223 = &At::Key(at, k1221);
        match k1221.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x1222, at1223).is_ok())
                    + usize::from(x1222.is_null());
                refuse(
                    matched != 1,
                    at1223,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x1222, at1223).is_ok())
                    + usize::from(x1222.is_null());
                refuse(
                    matched != 1,
                    at1223,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1223.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k1224, x1225) in v.as_object().into_iter().flatten() {
        let at1226 = &At::Key(at, k1224);
        match k1224.as_str() {
            "early_kill" => {
                refuse(!(x1225.is_boolean()), at1226, "not boolean")?;
            }
            _ => {
                return at1226.fail("unknown field");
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
    for (k1227, x1228) in v.as_object().into_iter().flatten() {
        let at1229 = &At::Key(at, k1227);
        match k1227.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x1228)), at1229, "not integer")?;
                refuse(below(x1228, 0), at1229, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x1228)), at1229, "not integer")?;
                refuse(below(x1228, 0), at1229, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x1228)), at1229, "not integer")?;
                refuse(below(x1228, 0), at1229, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x1228)), at1229, "not integer")?;
                refuse(below(x1228, 0), at1229, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x1228)), at1229, "not integer")?;
                refuse(below(x1228, 0), at1229, "below 0")?;
            }
            _ => {
                return at1229.fail("unknown field");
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
    for (k1230, x1231) in v.as_object().into_iter().flatten() {
        let at1232 = &At::Key(at, k1230);
        match k1230.as_str() {
            "template_ref" => {
                refuse(!(x1231.is_string()), at1232, "not string")?;
                refuse(chars_below(x1231, 1), at1232, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1231, 256),
                    at1232,
                    "longer than 256 characters",
                )?;
            }
            "tools_image" => {
                check_node_image_digest(x1231, at1232)?;
            }
            "backend" => {
                check_node_backend(x1231, at1232)?;
            }
            "cpu_template" => {
                refuse(!(x1231.is_string()), at1232, "not string")?;
                refuse(chars_below(x1231, 1), at1232, "shorter than 1 characters")?;
            }
            "resources" => {
                check_resource_request(x1231, at1232)?;
            }
            "class" => {
                check_sandbox_class(x1231, at1232)?;
            }
            "limits" => {
                check_sandbox_limits(x1231, at1232)?;
            }
            "labels" => {
                refuse(!(x1231.is_object()), at1232, "not object")?;
                for (k1233, x1234) in x1231.as_object().into_iter().flatten() {
                    let at1235 = &At::Key(at1232, k1233);
                    refuse(!(x1234.is_string()), at1235, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1231, at1232)?;
            }
            "effective_network" => {
                check_node_effective_network(x1231, at1232)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1231)), at1232, "not integer")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x1231)), at1232, "not integer")?;
                refuse(below(x1231, 0), at1232, "below 0")?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1231)), at1232, "not integer")?;
                refuse(below(x1231, 0), at1232, "below 0")?;
                refuse(above(x1231, 4294967294), at1232, "above 4294967294")?;
            }
            "application" => {
                check_template_start(x1231, at1232)?;
            }
            "env" => {
                refuse(!(x1231.is_object()), at1232, "not object")?;
                refuse(fields_above(x1231, 256), at1232, "more than 256 fields")?;
                for (k1236, x1237) in x1231.as_object().into_iter().flatten() {
                    let at1238 = &At::Key(at1232, k1236);
                    refuse(!(x1237.is_string()), at1238, "not string")?;
                    refuse(
                        chars_above(x1237, 32768),
                        at1238,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "vcpus_max" => {
                refuse(!(is_integer(x1231)), at1232, "not integer")?;
                refuse(below(x1231, 1), at1232, "below 1")?;
                refuse(above(x1231, 32), at1232, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x1231, at1232)?;
            }
            "mounts" => {
                refuse(!(x1231.is_array()), at1232, "not array")?;
                refuse(items_above(x1231, 64), at1232, "more than 64 items")?;
                for (i, x1239) in x1231.as_array().into_iter().flatten().enumerate() {
                    let at1240 = &At::Index(at1232, i);
                    check_node_mount_declaration(x1239, at1240)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x1231, at1232)?;
            }
            "toolkit_mounts" => {
                refuse(!(x1231.is_array()), at1232, "not array")?;
                refuse(items_above(x1231, 8), at1232, "more than 8 items")?;
                for (i, x1241) in x1231.as_array().into_iter().flatten().enumerate() {
                    let at1242 = &At::Index(at1232, i);
                    check_node_toolkit_mount(x1241, at1242)?;
                }
            }
            "export_path" => {
                refuse(!(x1231.is_string()), at1232, "not string")?;
                refuse(chars_below(x1231, 2), at1232, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1231, 4096),
                    at1232,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x1231.is_array()), at1232, "not array")?;
                refuse(items_above(x1231, 16), at1232, "more than 16 items")?;
                for (i, x1243) in x1231.as_array().into_iter().flatten().enumerate() {
                    let at1244 = &At::Index(at1232, i);
                    check_node_export(x1243, at1244)?;
                }
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1231, at1232)?;
            }
            _ => {
                return at1232.fail("unknown field");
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
    for (k1245, x1246) in v.as_object().into_iter().flatten() {
        let at1247 = &At::Key(at, k1245);
        match k1245.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x1246, at1247)?;
            }
            "container" => {
                refuse(!(x1246.is_string()), at1247, "not string")?;
                refuse(
                    chars_above(x1246, 1024),
                    at1247,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x1246.is_string()), at1247, "not string")?;
                refuse(
                    chars_above(x1246, 1048576),
                    at1247,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x1246.is_string()), at1247, "not string")?;
                refuse(
                    chars_above(x1246, 65536),
                    at1247,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x1246, at1247)?;
            }
            "error" => {
                refuse(!(x1246.is_string()), at1247, "not string")?;
                refuse(
                    chars_above(x1246, 1024),
                    at1247,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1247.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k1248, x1249) in v.as_object().into_iter().flatten() {
        let at1250 = &At::Key(at, k1248);
        match k1248.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1249, at1250)?;
            }
            "sentries" => {
                refuse(!(x1249.is_array()), at1250, "not array")?;
                refuse(items_above(x1249, 64), at1250, "more than 64 items")?;
                for (i, x1251) in x1249.as_array().into_iter().flatten().enumerate() {
                    let at1252 = &At::Index(at1250, i);
                    check_sandbox_sentry_dump(x1251, at1252)?;
                }
            }
            _ => {
                return at1250.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1253, x1254) in v.as_object().into_iter().flatten() {
        let at1255 = &At::Key(at, k1253);
        match k1253.as_str() {
            "containers" => {
                refuse(!(x1254.is_array()), at1255, "not array")?;
                refuse(items_above(x1254, 64), at1255, "more than 64 items")?;
                for (i, x1256) in x1254.as_array().into_iter().flatten().enumerate() {
                    let at1257 = &At::Index(at1255, i);
                    refuse(!(x1256.is_string()), at1257, "not string")?;
                    refuse(
                        chars_above(x1256, 1024),
                        at1257,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at1255.fail("unknown field");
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
    for (k1258, x1259) in v.as_object().into_iter().flatten() {
        let at1260 = &At::Key(at, k1258);
        match k1258.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x1259)), at1260, "not integer")?;
                refuse(below(x1259, 0), at1260, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x1259.is_boolean()), at1260, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x1259)), at1260, "not integer")?;
                refuse(below(x1259, 0), at1260, "below 0")?;
            }
            "stuck" => {
                refuse(!(x1259.is_array()), at1260, "not array")?;
                refuse(items_above(x1259, 1024), at1260, "more than 1024 items")?;
                for (i, x1261) in x1259.as_array().into_iter().flatten().enumerate() {
                    let at1262 = &At::Index(at1260, i);
                    check_sandbox_sentry_stuck(x1261, at1262)?;
                }
            }
            _ => {
                return at1260.fail("unknown field");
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
    for (k1263, x1264) in v.as_object().into_iter().flatten() {
        let at1265 = &At::Key(at, k1263);
        match k1263.as_str() {
            "name" => {
                refuse(!(x1264.is_string()), at1265, "not string")?;
                refuse(
                    chars_above(x1264, 128),
                    at1265,
                    "longer than 128 characters",
                )?;
            }
            "kind" => {
                refuse(!(x1264.is_string()), at1265, "not string")?;
                refuse(
                    !(matches!(x1264.as_str(), Some("counter" | "gauge"))),
                    at1265,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x1264.is_object()), at1265, "not object")?;
                for (k1266, x1267) in x1264.as_object().into_iter().flatten() {
                    let at1268 = &At::Key(at1265, k1266);
                    refuse(!(x1267.is_string()), at1268, "not string")?;
                    refuse(
                        chars_above(x1267, 256),
                        at1268,
                        "longer than 256 characters",
                    )?;
                }
            }
            "value" => {
                refuse(!(is_integer(x1264)), at1265, "not integer")?;
                refuse(below(x1264, 0), at1265, "below 0")?;
            }
            _ => {
                return at1265.fail("unknown field");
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
    for (k1269, x1270) in v.as_object().into_iter().flatten() {
        let at1271 = &At::Key(at, k1269);
        match k1269.as_str() {
            "execution_id" => {
                refuse(!(x1270.is_string()), at1271, "not string")?;
                refuse(!fits(&RE_4, x1270), at1271, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1270)), at1271, "not integer")?;
                refuse(below(x1270, 0), at1271, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x1270, at1271)?;
            }
            "container" => {
                refuse(!(x1270.is_string()), at1271, "not string")?;
                refuse(
                    chars_above(x1270, 1024),
                    at1271,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x1270.is_string()), at1271, "not string")?;
                refuse(
                    chars_above(x1270, 65536),
                    at1271,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x1270)), at1271, "not integer")?;
                refuse(below(x1270, 0), at1271, "below 0")?;
            }
            "metrics" => {
                refuse(!(x1270.is_array()), at1271, "not array")?;
                refuse(items_above(x1270, 4096), at1271, "more than 4096 items")?;
                for (i, x1272) in x1270.as_array().into_iter().flatten().enumerate() {
                    let at1273 = &At::Index(at1271, i);
                    check_sandbox_sentry_metric(x1272, at1273)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x1270, at1271)?;
            }
            "error" => {
                refuse(!(x1270.is_string()), at1271, "not string")?;
                refuse(
                    chars_above(x1270, 1024),
                    at1271,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1271.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k1274, x1275) in v.as_object().into_iter().flatten() {
        let at1276 = &At::Key(at, k1274);
        match k1274.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x1275)), at1276, "not integer")?;
                refuse(below(x1275, 0), at1276, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x1275)), at1276, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x1275)), at1276, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x1275)), at1276, "not integer")?;
            }
            "comm" => {
                refuse(!(x1275.is_string()), at1276, "not string")?;
                refuse(chars_above(x1275, 64), at1276, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x1275)), at1276, "not integer")?;
                refuse(below(x1275, 0), at1276, "below 0")?;
            }
            "request" => {
                refuse(!(x1275.is_string()), at1276, "not string")?;
                refuse(chars_above(x1275, 64), at1276, "longer than 64 characters")?;
            }
            _ => {
                return at1276.fail("unknown field");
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
    for (k1277, x1278) in v.as_object().into_iter().flatten() {
        let at1279 = &At::Key(at, k1277);
        match k1277.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1278, at1279)?;
            }
            "execution_id" => {
                check_execution_id(x1278, at1279)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x1278)), at1279, "not integer")?;
                refuse(below(x1278, 0), at1279, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x1278, at1279)?;
            }
            "network" => {
                check_sandbox_network_usage(x1278, at1279)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x1278, at1279)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x1278, at1279)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x1278)), at1279, "not integer")?;
                refuse(below(x1278, 0), at1279, "below 0")?;
            }
            _ => {
                return at1279.fail("unknown field");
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
    for (k1280, x1281) in v.as_object().into_iter().flatten() {
        let at1282 = &At::Key(at, k1280);
        match k1280.as_str() {
            "artifact_id" => {
                check_artifact_id(x1281, at1282)?;
            }
            "tenant_id" => {
                check_tenant_id(x1281, at1282)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1281.is_string()), at1282, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1281.is_string()), at1282, "not string")?;
                refuse(chars_below(x1281, 1), at1282, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1281, at1282)?;
            }
            "agent_wire" => {
                check_agent_wire(x1281, at1282)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1281, at1282).is_ok())
                    + usize::from(x1281.is_null());
                refuse(
                    matched != 1,
                    at1282,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1281, at1282)?;
            }
            "origin" => {
                check_node_instance_key(x1281, at1282)?;
            }
            "operation_id" => {
                check_operation_id(x1281, at1282)?;
            }
            _ => {
                return at1282.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sealed_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key_id"), at, "missing field key_id")?;
    refuse(missing(v, "sealed"), at, "missing field sealed")?;
    for (k1283, x1284) in v.as_object().into_iter().flatten() {
        let at1285 = &At::Key(at, k1283);
        match k1283.as_str() {
            "key_id" => {
                refuse(!(x1284.is_string()), at1285, "not string")?;
                refuse(
                    !fits(&RE_22, x1284),
                    at1285,
                    "does not match ^[0-9a-f]{16}$",
                )?;
            }
            "sealed" => {
                refuse(!(x1284.is_string()), at1285, "not string")?;
                refuse(chars_below(x1284, 38), at1285, "shorter than 38 characters")?;
                refuse(
                    chars_above(x1284, 131072),
                    at1285,
                    "longer than 131072 characters",
                )?;
                refuse(
                    !fits(&RE_23, x1284),
                    at1285,
                    "does not match ^[A-Za-z0-9_-]+$",
                )?;
            }
            _ => {
                return at1285.fail("unknown field");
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
    for (k1286, x1287) in v.as_object().into_iter().flatten() {
        let at1288 = &At::Key(at, k1286);
        match k1286.as_str() {
            "caller" => {
                check_node_instance_key(x1287, at1288)?;
            }
            "abandon" => {
                check_archive_abandon_request(x1287, at1288)?;
            }
            _ => {
                return at1288.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_archive_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1289, x1290) in v.as_object().into_iter().flatten() {
        let at1291 = &At::Key(at, k1289);
        match k1289.as_str() {
            "caller" => {
                check_node_instance_key(x1290, at1291)?;
            }
            "commit" => {
                check_archive_commit_request(x1290, at1291)?;
            }
            _ => {
                return at1291.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_distributed_templates(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    refuse(missing(v, "left_out"), at, "missing field left_out")?;
    for (k1292, x1293) in v.as_object().into_iter().flatten() {
        let at1294 = &At::Key(at, k1292);
        match k1292.as_str() {
            "templates" => {
                refuse(!(x1293.is_array()), at1294, "not array")?;
                refuse(items_above(x1293, 1024), at1294, "more than 1024 items")?;
                for (i, x1295) in x1293.as_array().into_iter().flatten().enumerate() {
                    let at1296 = &At::Index(at1294, i);
                    check_registered_template_ref(x1295, at1296)?;
                }
            }
            "left_out" => {
                refuse(!(is_integer(x1293)), at1294, "not integer")?;
                refuse(below(x1293, 0), at1294, "below 0")?;
            }
            _ => {
                return at1294.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1297, x1298) in v.as_object().into_iter().flatten() {
        let at1299 = &At::Key(at, k1297);
        match k1297.as_str() {
            "outcome" => {
                check_archive_commit_outcome(x1298, at1299)?;
            }
            "recovery" => {
                check_handoff_recovery(x1298, at1299)?;
            }
            _ => {
                return at1299.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1300, x1301) in v.as_object().into_iter().flatten() {
        let at1302 = &At::Key(at, k1300);
        match k1300.as_str() {
            "caller" => {
                check_node_instance_key(x1301, at1302)?;
            }
            "request" => {
                check_handoff_commit_request(x1301, at1302)?;
            }
            _ => {
                return at1302.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1303, x1304) in v.as_object().into_iter().flatten() {
        let at1305 = &At::Key(at, k1303);
        match k1303.as_str() {
            "caller" => {
                check_node_instance_key(x1304, at1305)?;
            }
            "commit" => {
                check_replica_commit_request(x1304, at1305)?;
            }
            _ => {
                return at1305.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_release(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1306, x1307) in v.as_object().into_iter().flatten() {
        let at1308 = &At::Key(at, k1306);
        match k1306.as_str() {
            "caller" => {
                check_node_instance_key(x1307, at1308)?;
            }
            "release" => {
                check_replica_release_request(x1307, at1308)?;
            }
            _ => {
                return at1308.fail("unknown field");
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
    for (k1309, x1310) in v.as_object().into_iter().flatten() {
        let at1311 = &At::Key(at, k1309);
        match k1309.as_str() {
            "reader" => {
                check_tenant_id(x1310, at1311)?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1310, at1311).is_ok())
                    + usize::from(x1310.is_null());
                refuse(
                    matched != 1,
                    at1311,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1310.is_boolean()), at1311, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1310.is_boolean()), at1311, "not boolean")?;
            }
            _ => {
                return at1311.fail("unknown field");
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
    for (k1312, x1313) in v.as_object().into_iter().flatten() {
        let at1314 = &At::Key(at, k1312);
        match k1312.as_str() {
            "templates" => {
                refuse(!(x1313.is_array()), at1314, "not array")?;
                for (i, x1315) in x1313.as_array().into_iter().flatten().enumerate() {
                    let at1316 = &At::Index(at1314, i);
                    check_store_template_record(x1315, at1316)?;
                }
            }
            "next" => {
                let matched = usize::from(check_store_template_page_m1(x1313, at1314).is_ok())
                    + usize::from(x1313.is_null());
                refuse(
                    matched != 1,
                    at1314,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1314.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_proofs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    for (k1317, x1318) in v.as_object().into_iter().flatten() {
        let at1319 = &At::Key(at, k1317);
        match k1317.as_str() {
            "objects" => {
                refuse(!(x1318.is_array()), at1319, "not array")?;
                refuse(items_below(x1318, 1), at1319, "fewer than 1 items")?;
                refuse(items_above(x1318, 64), at1319, "more than 64 items")?;
                for (i, x1320) in x1318.as_array().into_iter().flatten().enumerate() {
                    let at1321 = &At::Index(at1319, i);
                    check_origin_object_name(x1320, at1321)?;
                }
            }
            _ => {
                return at1319.fail("unknown field");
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
    for (k1322, x1323) in v.as_object().into_iter().flatten() {
        let at1324 = &At::Key(at, k1322);
        match k1322.as_str() {
            "runtime" => {
                check_template_runtime(x1323, at1324)?;
            }
            "artifact_id" => {
                check_artifact_id(x1323, at1324)?;
            }
            "owner" => {
                check_tenant_id(x1323, at1324)?;
            }
            "name" => {
                refuse(!(x1323.is_string()), at1324, "not string")?;
                refuse(
                    !fits(&RE_24, x1323),
                    at1324,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "version" => {
                refuse(!(is_integer(x1323)), at1324, "not integer")?;
                refuse(below(x1323, 1), at1324, "below 1")?;
                refuse(above(x1323, 4294967295), at1324, "above 4294967295")?;
            }
            "backend" => {
                check_node_backend(x1323, at1324)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1323, at1324)?;
            }
            "origin" => {
                refuse(!(x1323.is_string()), at1324, "not string")?;
            }
            "durable_location" => {
                refuse(!(x1323.is_string()), at1324, "not string")?;
                refuse(chars_below(x1323, 1), at1324, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1323.is_array()), at1324, "not array")?;
                refuse(items_above(x1323, 4096), at1324, "more than 4096 items")?;
                for (i, x1325) in x1323.as_array().into_iter().flatten().enumerate() {
                    let at1326 = &At::Index(at1324, i);
                    check_object_copy_ref(x1325, at1326)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1323.is_array()), at1324, "not array")?;
                refuse(items_above(x1323, 5), at1324, "more than 5 items")?;
                for (i, x1327) in x1323.as_array().into_iter().flatten().enumerate() {
                    let at1328 = &At::Index(at1324, i);
                    refuse(!(x1327.is_object()), at1328, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1323)), at1324, "not integer")?;
                refuse(below(x1323, 0), at1324, "below 0")?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1323, at1324).is_ok())
                    + usize::from(x1323.is_null());
                refuse(
                    matched != 1,
                    at1324,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1323.is_boolean()), at1324, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1323.is_boolean()), at1324, "not boolean")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1323)), at1324, "not integer")?;
            }
            "created" => {
                refuse(!(x1323.is_boolean()), at1324, "not boolean")?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x1323, at1324).is_ok())
                    + usize::from(x1323.is_null());
                refuse(
                    matched != 1,
                    at1324,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "startups" => {
                refuse(!(x1323.is_array()), at1324, "not array")?;
                refuse(items_above(x1323, 8), at1324, "more than 8 items")?;
                for (i, x1329) in x1323.as_array().into_iter().flatten().enumerate() {
                    let at1330 = &At::Index(at1324, i);
                    check_template_startup(x1329, at1330)?;
                }
            }
            "startup_artifacts" => {
                refuse(!(x1323.is_array()), at1324, "not array")?;
                refuse(items_above(x1323, 8), at1324, "more than 8 items")?;
                for (i, x1331) in x1323.as_array().into_iter().flatten().enumerate() {
                    let at1332 = &At::Index(at1324, i);
                    check_internal_artifact_record(x1331, at1332)?;
                }
            }
            "mount_slots" => {
                refuse(!(x1323.is_array()), at1324, "not array")?;
                refuse(items_above(x1323, 16), at1324, "more than 16 items")?;
                for (i, x1333) in x1323.as_array().into_iter().flatten().enumerate() {
                    let at1334 = &At::Index(at1324, i);
                    check_template_mount_slot(x1333, at1334)?;
                }
            }
            "tools" => {
                check_template_tools(x1323, at1324)?;
            }
            _ => {
                return at1324.fail("unknown field");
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
    for (k1335, x1336) in v.as_object().into_iter().flatten() {
        let at1337 = &At::Key(at, k1335);
        match k1335.as_str() {
            "runtime" => {
                check_template_runtime(x1336, at1337)?;
            }
            "artifact_id" => {
                check_artifact_id(x1336, at1337)?;
            }
            "owner" => {
                check_tenant_id(x1336, at1337)?;
            }
            "name" => {
                refuse(!(x1336.is_string()), at1337, "not string")?;
                refuse(
                    !fits(&RE_24, x1336),
                    at1337,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "created_by" => {
                refuse(!(x1336.is_string()), at1337, "not string")?;
            }
            "backend" => {
                check_node_backend(x1336, at1337)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1336, at1337)?;
            }
            "origin" => {
                refuse(!(x1336.is_string()), at1337, "not string")?;
                refuse(chars_below(x1336, 1), at1337, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1336, 128),
                    at1337,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1336.is_string()), at1337, "not string")?;
                refuse(chars_below(x1336, 1), at1337, "shorter than 1 characters")?;
            }
            "object_digests" => {
                refuse(!(x1336.is_array()), at1337, "not array")?;
                refuse(items_above(x1336, 4096), at1337, "more than 4096 items")?;
                refuse(!unique(x1336), at1337, "items repeat")?;
                for (i, x1338) in x1336.as_array().into_iter().flatten().enumerate() {
                    let at1339 = &At::Index(at1337, i);
                    check_manifest_digest(x1338, at1339)?;
                }
            }
            "copies" => {
                refuse(!(x1336.is_array()), at1337, "not array")?;
                refuse(items_above(x1336, 4096), at1337, "more than 4096 items")?;
                for (i, x1340) in x1336.as_array().into_iter().flatten().enumerate() {
                    let at1341 = &At::Index(at1337, i);
                    check_object_copy_ref(x1340, at1341)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1336.is_array()), at1337, "not array")?;
                refuse(items_above(x1336, 5), at1337, "more than 5 items")?;
                for (i, x1342) in x1336.as_array().into_iter().flatten().enumerate() {
                    let at1343 = &At::Index(at1337, i);
                    refuse(!(x1342.is_object()), at1343, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1336)), at1337, "not integer")?;
                refuse(below(x1336, 0), at1337, "below 0")?;
            }
            "grants" => {
                refuse(!(x1336.is_array()), at1337, "not array")?;
                refuse(items_above(x1336, 1024), at1337, "more than 1024 items")?;
                refuse(!unique(x1336), at1337, "items repeat")?;
                for (i, x1344) in x1336.as_array().into_iter().flatten().enumerate() {
                    let at1345 = &At::Index(at1337, i);
                    check_tenant_id(x1344, at1345)?;
                }
            }
            "start" => {
                check_template_start(x1336, at1337)?;
            }
            "startup" => {
                check_template_startup(x1336, at1337)?;
            }
            "mount_slots" => {
                refuse(!(x1336.is_array()), at1337, "not array")?;
                refuse(items_above(x1336, 16), at1337, "more than 16 items")?;
                for (i, x1346) in x1336.as_array().into_iter().flatten().enumerate() {
                    let at1347 = &At::Index(at1337, i);
                    check_template_mount_slot(x1346, at1347)?;
                }
            }
            "verified" => {
                refuse(!(x1336.is_array()), at1337, "not array")?;
                refuse(items_above(x1336, 64), at1337, "more than 64 items")?;
                refuse(!unique(x1336), at1337, "items repeat")?;
                for (i, x1348) in x1336.as_array().into_iter().flatten().enumerate() {
                    let at1349 = &At::Index(at1337, i);
                    check_origin_object_name(x1348, at1349)?;
                }
            }
            "source_artifact_id" => {
                check_artifact_id(x1336, at1337)?;
            }
            "tools_release" => {
                check_tools_release_name(x1336, at1337)?;
            }
            _ => {
                return at1337.fail("unknown field");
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
    for (k1350, x1351) in v.as_object().into_iter().flatten() {
        let at1352 = &At::Key(at, k1350);
        match k1350.as_str() {
            "owner" => {
                check_tenant_id(x1351, at1352)?;
            }
            "template" => {
                check_artifact_id(x1351, at1352)?;
            }
            "startup" => {
                check_template_startup(x1351, at1352)?;
            }
            _ => {
                return at1352.fail("unknown field");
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
    for (k1353, x1354) in v.as_object().into_iter().flatten() {
        let at1355 = &At::Key(at, k1353);
        match k1353.as_str() {
            "id" => {
                check_artifact_id(x1354, at1355)?;
            }
            "tenant_id" => {
                check_tenant_id(x1354, at1355)?;
            }
            "state" => {
                check_store_toolkit_state(x1354, at1355)?;
            }
            "description" => {
                refuse(!(x1354.is_string()), at1355, "not string")?;
                refuse(
                    chars_above(x1354, 1024),
                    at1355,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1354, at1355)?;
            }
            "pushed" => {
                refuse(!(x1354.is_boolean()), at1355, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1354, at1355)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1354)), at1355, "not integer")?;
                refuse(below(x1354, 1), at1355, "below 1")?;
            }
            "error" => {
                refuse(!(x1354.is_string()), at1355, "not string")?;
                refuse(
                    chars_above(x1354, 4096),
                    at1355,
                    "longer than 4096 characters",
                )?;
            }
            "operation_id" => {
                check_operation_id(x1354, at1355)?;
            }
            "copy" => {
                refuse(!(x1354.is_string()), at1355, "not string")?;
                refuse(!fits(&RE_4, x1354), at1355, "does not match ^[0-9a-f]{32}$")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1354)), at1355, "not integer")?;
            }
            _ => {
                return at1355.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_body(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1356, x1357) in v.as_object().into_iter().flatten() {
        let at1358 = &At::Key(at, k1356);
        match k1356.as_str() {
            "description" => {
                refuse(!(x1357.is_string()), at1358, "not string")?;
                refuse(
                    chars_above(x1357, 1024),
                    at1358,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1357, at1358)?;
            }
            "pushed" => {
                refuse(!(x1357.is_boolean()), at1358, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1357, at1358)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1357)), at1358, "not integer")?;
                refuse(below(x1357, 1), at1358, "below 1")?;
            }
            "origin" => {
                refuse(!(x1357.is_string()), at1358, "not string")?;
                refuse(chars_below(x1357, 1), at1358, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1357, 256),
                    at1358,
                    "longer than 256 characters",
                )?;
            }
            "error" => {
                refuse(!(x1357.is_string()), at1358, "not string")?;
                refuse(
                    chars_above(x1357, 4096),
                    at1358,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1358.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "epoch"), at, "missing field epoch")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    refuse(missing(v, "hosts"), at, "missing field hosts")?;
    for (k1359, x1360) in v.as_object().into_iter().flatten() {
        let at1361 = &At::Key(at, k1359);
        match k1359.as_str() {
            "epoch" => {
                check_feed_epoch(x1360, at1361)?;
            }
            "revision" => {
                refuse(!(is_integer(x1360)), at1361, "not integer")?;
                refuse(below(x1360, 0), at1361, "below 0")?;
            }
            "toolkits" => {
                refuse(!(x1360.is_array()), at1361, "not array")?;
                for (i, x1362) in x1360.as_array().into_iter().flatten().enumerate() {
                    let at1363 = &At::Index(at1361, i);
                    check_store_toolkit(x1362, at1363)?;
                }
            }
            "hosts" => {
                refuse(!(x1360.is_array()), at1361, "not array")?;
                refuse(items_above(x1360, 256), at1361, "more than 256 items")?;
                for (i, x1364) in x1360.as_array().into_iter().flatten().enumerate() {
                    let at1365 = &At::Index(at1361, i);
                    check_toolkit_host(x1364, at1365)?;
                }
            }
            _ => {
                return at1361.fail("unknown field");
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
    for (k1366, x1367) in v.as_object().into_iter().flatten() {
        let at1368 = &At::Key(at, k1366);
        match k1366.as_str() {
            "failure" => {
                let matched = usize::from(check_warm_failure(x1367, at1368).is_ok())
                    + usize::from(x1367.is_null());
                refuse(
                    matched != 1,
                    at1368,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1368.fail("unknown field");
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
    for (k1369, x1370) in v.as_object().into_iter().flatten() {
        let at1371 = &At::Key(at, k1369);
        match k1369.as_str() {
            "tenant_id" => {
                check_tenant_id(x1370, at1371)?;
            }
            "id" => {
                check_warm_profile_id(x1370, at1371)?;
            }
            "source" => {
                check_warm_source(x1370, at1371)?;
            }
            "count" => {
                refuse(!(is_integer(x1370)), at1371, "not integer")?;
                refuse(below(x1370, 1), at1371, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1370)), at1371, "not integer")?;
                refuse(below(x1370, 0), at1371, "below 0")?;
            }
            "network" => {
                check_network_input(x1370, at1371)?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x1370, at1371).is_ok())
                    + usize::from(x1370.is_null());
                refuse(
                    matched != 1,
                    at1371,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x1370)), at1371, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1370)), at1371, "not integer")?;
            }
            _ => {
                return at1371.fail("unknown field");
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
    for (k1372, x1373) in v.as_object().into_iter().flatten() {
        let at1374 = &At::Key(at, k1372);
        match k1372.as_str() {
            "source" => {
                check_warm_source(x1373, at1374)?;
            }
            "count" => {
                refuse(!(is_integer(x1373)), at1374, "not integer")?;
                refuse(below(x1373, 1), at1374, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1373)), at1374, "not integer")?;
                refuse(below(x1373, 0), at1374, "below 0")?;
            }
            "network" => {
                check_network_input(x1373, at1374)?;
            }
            "budget" => {
                refuse(!(is_integer(x1373)), at1374, "not integer")?;
                refuse(below(x1373, 0), at1374, "below 0")?;
            }
            _ => {
                return at1374.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k1375, x1376) in v.as_object().into_iter().flatten() {
        let at1377 = &At::Key(at, k1375);
        match k1375.as_str() {
            "kind" => {
                refuse(!(x1376.is_string()), at1377, "not string")?;
                refuse(
                    !(matches!(x1376.as_str(), Some("tcp"))),
                    at1377,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x1376)), at1377, "not integer")?;
                refuse(below(x1376, 1), at1377, "below 1")?;
                refuse(above(x1376, 65535), at1377, "above 65535")?;
            }
            _ => {
                return at1377.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_catalog_changes(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "epoch"), at, "missing field epoch")?;
    refuse(missing(v, "reset"), at, "missing field reset")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "entries"), at, "missing field entries")?;
    refuse(missing(v, "complete"), at, "missing field complete")?;
    for (k1378, x1379) in v.as_object().into_iter().flatten() {
        let at1380 = &At::Key(at, k1378);
        match k1378.as_str() {
            "epoch" => {
                check_feed_epoch(x1379, at1380)?;
            }
            "reset" => {
                refuse(!(x1379.is_boolean()), at1380, "not boolean")?;
            }
            "generation" => {
                refuse(!(is_integer(x1379)), at1380, "not integer")?;
                refuse(below(x1379, 0), at1380, "below 0")?;
            }
            "entries" => {
                refuse(!(x1379.is_array()), at1380, "not array")?;
                for (i, x1381) in x1379.as_array().into_iter().flatten().enumerate() {
                    let at1382 = &At::Index(at1380, i);
                    check_template_catalog_entry(x1381, at1382)?;
                }
            }
            "complete" => {
                refuse(!(x1379.is_boolean()), at1380, "not boolean")?;
            }
            _ => {
                return at1380.fail("unknown field");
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
    for (k1383, x1384) in v.as_object().into_iter().flatten() {
        let at1385 = &At::Key(at, k1383);
        match k1383.as_str() {
            "owner" => {
                check_tenant_id(x1384, at1385)?;
            }
            "name" => {
                refuse(!(x1384.is_string()), at1385, "not string")?;
            }
            "latest" => {
                check_template_catalog_version(x1384, at1385)?;
            }
            "ready_snapshot" => {
                let matched = usize::from(check_template_catalog_version(x1384, at1385).is_ok())
                    + usize::from(x1384.is_null());
                refuse(
                    matched != 1,
                    at1385,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1385.fail("unknown field");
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
    refuse(missing(v, "epoch"), at, "missing field epoch")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "entries"), at, "missing field entries")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k1386, x1387) in v.as_object().into_iter().flatten() {
        let at1388 = &At::Key(at, k1386);
        match k1386.as_str() {
            "epoch" => {
                check_feed_epoch(x1387, at1388)?;
            }
            "generation" => {
                refuse(!(is_integer(x1387)), at1388, "not integer")?;
                refuse(below(x1387, 0), at1388, "below 0")?;
            }
            "entries" => {
                refuse(!(x1387.is_array()), at1388, "not array")?;
                for (i, x1389) in x1387.as_array().into_iter().flatten().enumerate() {
                    let at1390 = &At::Index(at1388, i);
                    check_template_catalog_entry(x1389, at1390)?;
                }
            }
            "next" => {
                let matched = usize::from(check_template_catalog_page_m1(x1387, at1388).is_ok())
                    + usize::from(x1387.is_null());
                refuse(
                    matched != 1,
                    at1388,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1388.fail("unknown field");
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
    for (k1391, x1392) in v.as_object().into_iter().flatten() {
        let at1393 = &At::Key(at, k1391);
        match k1391.as_str() {
            "record" => {
                check_store_template_record(x1392, at1393)?;
            }
            "published" => {
                refuse(!(x1392.is_boolean()), at1393, "not boolean")?;
            }
            "grants" => {
                refuse(!(x1392.is_array()), at1393, "not array")?;
                refuse(items_above(x1392, 1024), at1393, "more than 1024 items")?;
                for (i, x1394) in x1392.as_array().into_iter().flatten().enumerate() {
                    let at1395 = &At::Index(at1393, i);
                    check_tenant_id(x1394, at1395)?;
                }
            }
            "ready" => {
                refuse(!(x1392.is_boolean()), at1393, "not boolean")?;
            }
            _ => {
                return at1393.fail("unknown field");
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
    for (k1396, x1397) in v.as_object().into_iter().flatten() {
        let at1398 = &At::Key(at, k1396);
        match k1396.as_str() {
            "logical_sector_bytes" => {
                refuse(!(is_integer(x1397)), at1398, "not integer")?;
                refuse(below(x1397, 1), at1398, "below 1")?;
            }
            "physical_sector_bytes" => {
                refuse(!(is_integer(x1397)), at1398, "not integer")?;
                refuse(below(x1397, 1), at1398, "below 1")?;
            }
            _ => {
                return at1398.fail("unknown field");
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
    for (k1399, x1400) in v.as_object().into_iter().flatten() {
        let at1401 = &At::Key(at, k1399);
        match k1399.as_str() {
            "sha256" => {
                refuse(!(x1400.is_string()), at1401, "not string")?;
                refuse(!fits(&RE_1, x1400), at1401, "does not match ^[0-9a-f]{64}$")?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1400)), at1401, "not integer")?;
                refuse(below(x1400, 1), at1401, "below 1")?;
            }
            _ => {
                return at1401.fail("unknown field");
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
    for (k1402, x1403) in v.as_object().into_iter().flatten() {
        let at1404 = &At::Key(at, k1402);
        match k1402.as_str() {
            "kind" => {
                refuse(!(x1403.is_string()), at1404, "not string")?;
                refuse(
                    !(matches!(x1403.as_str(), Some("uefi"))),
                    at1404,
                    "not a value of the enumeration",
                )?;
            }
            "firmware" => {
                check_template_firmware(x1403, at1404)?;
            }
            "firmware_state" => {
                refuse(!(x1403.is_string()), at1404, "not string")?;
                refuse(
                    !(matches!(x1403.as_str(), Some("volatile"))),
                    at1404,
                    "not a value of the enumeration",
                )?;
            }
            "disk" => {
                check_template_disk_sectors(x1403, at1404)?;
            }
            "vm_shape" => {
                check_template_vm_shape(x1403, at1404)?;
            }
            _ => {
                return at1404.fail("unknown field");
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
    for (k1405, x1406) in v.as_object().into_iter().flatten() {
        let at1407 = &At::Key(at, k1405);
        match k1405.as_str() {
            "action" => {
                check_template_hook_action(x1406, at1407)?;
            }
            "mode" => {
                check_template_hook_mode(x1406, at1407)?;
            }
            "on_failure" => {
                check_template_hook_failure(x1406, at1407)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1406)), at1407, "not integer")?;
                refuse(below(x1406, 100), at1407, "below 100")?;
                refuse(above(x1406, 600000), at1407, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x1406, at1407)?;
            }
            _ => {
                return at1407.fail("unknown field");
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
    for (k1408, x1409) in v.as_object().into_iter().flatten() {
        let at1410 = &At::Key(at, k1408);
        match k1408.as_str() {
            "before_checkpoint" => {
                check_template_hook(x1409, at1410)?;
            }
            "after_restore" => {
                check_template_hook(x1409, at1410)?;
            }
            _ => {
                return at1410.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_kernel_boot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k1411, x1412) in v.as_object().into_iter().flatten() {
        let at1413 = &At::Key(at, k1411);
        match k1411.as_str() {
            "kind" => {
                refuse(!(x1412.is_string()), at1413, "not string")?;
                refuse(
                    !(matches!(x1412.as_str(), Some("linux_kernel"))),
                    at1413,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1413.fail("unknown field");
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
    for (k1414, x1415) in v.as_object().into_iter().flatten() {
        let at1416 = &At::Key(at, k1414);
        match k1414.as_str() {
            "probe" => {
                check_template_liveness_probe(x1415, at1416)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1415)), at1416, "not integer")?;
                refuse(below(x1415, 1000), at1416, "below 1000")?;
                refuse(above(x1415, 600000), at1416, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1415)), at1416, "not integer")?;
                refuse(below(x1415, 100), at1416, "below 100")?;
                refuse(above(x1415, 60000), at1416, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x1415)), at1416, "not integer")?;
                refuse(below(x1415, 1), at1416, "below 1")?;
                refuse(above(x1415, 100), at1416, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x1415)), at1416, "not integer")?;
                refuse(below(x1415, 0), at1416, "below 0")?;
                refuse(above(x1415, 3600000), at1416, "above 3600000")?;
            }
            _ => {
                return at1416.fail("unknown field");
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
    for (k1417, x1418) in v.as_object().into_iter().flatten() {
        let at1419 = &At::Key(at, k1417);
        match k1417.as_str() {
            "name" => {
                refuse(!(x1418.is_string()), at1419, "not string")?;
                refuse(chars_above(x1418, 32), at1419, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_12, x1418),
                    at1419,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x1418.is_string()), at1419, "not string")?;
                refuse(chars_below(x1418, 2), at1419, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1418, 4096),
                    at1419,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x1418.is_string()), at1419, "not string")?;
                refuse(chars_above(x1418, 64), at1419, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_13, x1418),
                    at1419,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x1418.is_string()), at1419, "not string")?;
                refuse(chars_below(x1418, 1), at1419, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1418, 256),
                    at1419,
                    "longer than 256 characters",
                )?;
            }
            "access" => {
                check_sandbox_mount_access(x1418, at1419)?;
            }
            "required" => {
                refuse(!(x1418.is_boolean()), at1419, "not boolean")?;
            }
            _ => {
                return at1419.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_platform(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "os"), at, "missing field os")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    for (k1420, x1421) in v.as_object().into_iter().flatten() {
        let at1422 = &At::Key(at, k1420);
        match k1420.as_str() {
            "os" => {
                refuse(!(x1421.is_string()), at1422, "not string")?;
                refuse(
                    !(matches!(
                        x1421.as_str(),
                        Some("linux" | "android" | "windows" | "macos")
                    )),
                    at1422,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1421.is_string()), at1422, "not string")?;
                refuse(
                    !(matches!(x1421.as_str(), Some("x86_64" | "aarch64"))),
                    at1422,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1422.fail("unknown field");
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
    for (k1423, x1424) in v.as_object().into_iter().flatten() {
        let at1425 = &At::Key(at, k1423);
        match k1423.as_str() {
            "request" => {
                check_node_template_publish_request(x1424, at1425)?;
            }
            "backend" => {
                check_node_backend(x1424, at1425)?;
            }
            "name" => {
                refuse(!(x1424.is_string()), at1425, "not string")?;
                refuse(
                    !fits(&RE_24, x1424),
                    at1425,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x1424, at1425)?;
            }
            "grants" => {
                refuse(!(x1424.is_array()), at1425, "not array")?;
                refuse(items_above(x1424, 1024), at1425, "more than 1024 items")?;
                refuse(!unique(x1424), at1425, "items repeat")?;
                for (i, x1426) in x1424.as_array().into_iter().flatten().enumerate() {
                    let at1427 = &At::Index(at1425, i);
                    check_tenant_id(x1426, at1427)?;
                }
            }
            "start" => {
                check_template_start(x1424, at1425)?;
            }
            "startup" => {
                check_published_startup_plan(x1424, at1425)?;
            }
            _ => {
                return at1425.fail("unknown field");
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
    for (k1428, x1429) in v.as_object().into_iter().flatten() {
        let at1430 = &At::Key(at, k1428);
        match k1428.as_str() {
            "probe" => {
                check_readiness_probe(x1429, at1430)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1429)), at1430, "not integer")?;
                refuse(below(x1429, 100), at1430, "below 100")?;
                refuse(above(x1429, 60000), at1430, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x1429)), at1430, "not integer")?;
                refuse(below(x1429, 1), at1430, "below 1")?;
                refuse(above(x1429, 1800), at1430, "above 1800")?;
            }
            _ => {
                return at1430.fail("unknown field");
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
    for (k1431, x1432) in v.as_object().into_iter().flatten() {
        let at1433 = &At::Key(at, k1431);
        match k1431.as_str() {
            "platform" => {
                check_template_platform(x1432, at1433)?;
            }
            "boot" => {
                let matched = usize::from(check_template_kernel_boot(x1432, at1433).is_ok())
                    + usize::from(check_template_firmware_boot(x1432, at1433).is_ok());
                refuse(
                    matched != 1,
                    at1433,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1433.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_sentry_options(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1434, x1435) in v.as_object().into_iter().flatten() {
        let at1436 = &At::Key(at, k1434);
        match k1434.as_str() {
            "cpu_mitigations" => {
                refuse(!(x1435.is_boolean()), at1436, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x1435.is_boolean()), at1436, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x1435.is_boolean()), at1436, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x1435.is_boolean()), at1436, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x1435.is_boolean()), at1436, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x1435.is_boolean()), at1436, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x1435.is_boolean()), at1436, "not boolean")?;
            }
            _ => {
                return at1436.fail("unknown field");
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
    for (k1437, x1438) in v.as_object().into_iter().flatten() {
        let at1439 = &At::Key(at, k1437);
        match k1437.as_str() {
            "stop" => {
                check_application_stop(x1438, at1439)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1438)), at1439, "not integer")?;
                refuse(below(x1438, 0), at1439, "below 0")?;
                refuse(above(x1438, 4294967294), at1439, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x1438.is_array()), at1439, "not array")?;
                refuse(items_below(x1438, 1), at1439, "fewer than 1 items")?;
                refuse(items_above(x1438, 256), at1439, "more than 256 items")?;
                for (i, x1440) in x1438.as_array().into_iter().flatten().enumerate() {
                    let at1441 = &At::Index(at1439, i);
                    refuse(!(x1440.is_string()), at1441, "not string")?;
                    refuse(chars_below(x1440, 1), at1441, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x1440, 4096),
                        at1441,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x1438.is_object()), at1439, "not object")?;
                refuse(fields_above(x1438, 128), at1439, "more than 128 fields")?;
                for (k1442, x1443) in x1438.as_object().into_iter().flatten() {
                    let at1444 = &At::Key(at1439, k1442);
                    refuse(!(x1443.is_string()), at1444, "not string")?;
                    refuse(
                        chars_above(x1443, 32768),
                        at1444,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x1438, at1439).is_ok())
                    + usize::from(x1438.is_null());
                refuse(
                    matched != 1,
                    at1439,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x1438, at1439).is_ok())
                    + usize::from(x1438.is_null());
                refuse(
                    matched != 1,
                    at1439,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x1438, at1439)?;
            }
            "liveness" => {
                check_template_liveness(x1438, at1439)?;
            }
            "restart" => {
                check_template_restart(x1438, at1439)?;
            }
            "envd" => {
                refuse(!(x1438.is_boolean()), at1439, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x1438.is_boolean()), at1439, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x1438, at1439)?;
            }
            "disk_atime" => {
                check_disk_atime(x1438, at1439)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1438)), at1439, "not integer")?;
                refuse(below(x1438, 1), at1439, "below 1")?;
                refuse(above(x1438, 1048576), at1439, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x1438, at1439)?;
            }
            _ => {
                return at1439.fail("unknown field");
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
    for (k1445, x1446) in v.as_object().into_iter().flatten() {
        let at1447 = &At::Key(at, k1445);
        match k1445.as_str() {
            "artifact_id" => {
                check_artifact_id(x1446, at1447)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1446)), at1447, "not integer")?;
                refuse(below(x1446, 1), at1447, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1446)), at1447, "not integer")?;
                refuse(below(x1446, 128), at1447, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1446, at1447)?;
            }
            "class" => {
                check_node_class(x1446, at1447)?;
            }
            "tools_drive_digest" => {
                refuse(!(x1446.is_string()), at1447, "not string")?;
                refuse(
                    !fits(&RE_3, x1446),
                    at1447,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "built_at" => {
                refuse(!(is_integer(x1446)), at1447, "not integer")?;
            }
            "producer" => {
                check_template_startup_producer(x1446, at1447)?;
            }
            _ => {
                return at1447.fail("unknown field");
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
    for (k1448, x1449) in v.as_object().into_iter().flatten() {
        let at1450 = &At::Key(at, k1448);
        match k1448.as_str() {
            "accepted_fence" => {
                refuse(!(is_integer(x1449)), at1450, "not integer")?;
                refuse(below(x1449, 1), at1450, "below 1")?;
            }
            "accepted_revision" => {
                refuse(!(is_integer(x1449)), at1450, "not integer")?;
                refuse(below(x1449, 1), at1450, "below 1")?;
            }
            "refused" => {
                refuse(!(x1449.is_array()), at1450, "not array")?;
                refuse(items_above(x1449, 1024), at1450, "more than 1024 items")?;
                for (i, x1451) in x1449.as_array().into_iter().flatten().enumerate() {
                    let at1452 = &At::Index(at1450, i);
                    check_template_target_refusal(x1451, at1452)?;
                }
            }
            _ => {
                return at1450.fail("unknown field");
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
    for (k1453, x1454) in v.as_object().into_iter().flatten() {
        let at1455 = &At::Key(at, k1453);
        match k1453.as_str() {
            "fence" => {
                refuse(!(is_integer(x1454)), at1455, "not integer")?;
                refuse(below(x1454, 1), at1455, "below 1")?;
            }
            "revision" => {
                refuse(!(is_integer(x1454)), at1455, "not integer")?;
                refuse(below(x1454, 1), at1455, "below 1")?;
            }
            "templates" => {
                refuse(!(x1454.is_array()), at1455, "not array")?;
                refuse(items_above(x1454, 1024), at1455, "more than 1024 items")?;
                for (i, x1456) in x1454.as_array().into_iter().flatten().enumerate() {
                    let at1457 = &At::Index(at1455, i);
                    check_registered_template_ref(x1456, at1457)?;
                }
            }
            "toolkits" => {
                refuse(!(x1454.is_array()), at1455, "not array")?;
                refuse(items_above(x1454, 8192), at1455, "more than 8192 items")?;
                for (i, x1458) in x1454.as_array().into_iter().flatten().enumerate() {
                    let at1459 = &At::Index(at1455, i);
                    check_pushed_toolkit(x1458, at1459)?;
                }
            }
            "tools" => {
                refuse(!(x1454.is_array()), at1455, "not array")?;
                refuse(items_above(x1454, 256), at1455, "more than 256 items")?;
                for (i, x1460) in x1454.as_array().into_iter().flatten().enumerate() {
                    let at1461 = &At::Index(at1455, i);
                    check_tools_image(x1460, at1461)?;
                }
            }
            "kernels" => {
                refuse(!(x1454.is_array()), at1455, "not array")?;
                refuse(items_above(x1454, 256), at1455, "more than 256 items")?;
                for (i, x1462) in x1454.as_array().into_iter().flatten().enumerate() {
                    let at1463 = &At::Index(at1455, i);
                    check_tools_kernel(x1462, at1463)?;
                }
            }
            _ => {
                return at1455.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_target_refusal(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k1464, x1465) in v.as_object().into_iter().flatten() {
        let at1466 = &At::Key(at, k1464);
        match k1464.as_str() {
            "artifact_id" => {
                check_artifact_id(x1465, at1466)?;
            }
            "reason" => {
                refuse(!(x1465.is_string()), at1466, "not string")?;
                refuse(
                    !(matches!(
                        x1465.as_str(),
                        Some(
                            "origin_not_read"
                                | "backend_not_linked"
                                | "duplicate"
                                | "disks_not_served"
                        )
                    )),
                    at1466,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1466.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_tools(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    refuse(missing(v, "image"), at, "missing field image")?;
    for (k1467, x1468) in v.as_object().into_iter().flatten() {
        let at1469 = &At::Key(at, k1467);
        match k1467.as_str() {
            "release" => {
                check_tools_release_name(x1468, at1469)?;
            }
            "image" => {
                check_tools_image(x1468, at1469)?;
            }
            "kernel" => {
                check_tools_kernel(x1468, at1469)?;
            }
            _ => {
                return at1469.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_vm_shape(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "memory_mib"), at, "missing field memory_mib")?;
    for (k1470, x1471) in v.as_object().into_iter().flatten() {
        let at1472 = &At::Key(at, k1470);
        match k1470.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1471)), at1472, "not integer")?;
                refuse(below(x1471, 1), at1472, "below 1")?;
            }
            "memory_mib" => {
                refuse(!(is_integer(x1471)), at1472, "not integer")?;
                refuse(below(x1471, 1), at1472, "below 1")?;
            }
            _ => {
                return at1472.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenancy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_25, v),
        at,
        "does not match ^(0|[1-9][0-9]{0,19})$",
    )?;
    Ok(())
}

fn check_tenant_archived_count(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "archived"), at, "missing field archived")?;
    for (k1473, x1474) in v.as_object().into_iter().flatten() {
        let at1475 = &At::Key(at, k1473);
        match k1473.as_str() {
            "tenant_id" => {
                check_tenant_id(x1474, at1475)?;
            }
            "archived" => {
                refuse(!(is_integer(x1474)), at1475, "not integer")?;
                refuse(below(x1474, 1), at1475, "below 1")?;
            }
            _ => {
                return at1475.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 8), at, "shorter than 8 characters")?;
    refuse(chars_above(v, 8), at, "longer than 8 characters")?;
    refuse(!fits(&RE_16, v), at, "does not match ^[a-z0-9]{8}$")?;
    Ok(())
}

fn check_tenant_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 63), at, "longer than 63 characters")?;
    refuse(
        !fits(&RE_11, v),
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
    for (k1476, x1477) in v.as_object().into_iter().flatten() {
        let at1478 = &At::Key(at, k1476);
        match k1476.as_str() {
            "tenant_id" => {
                check_tenant_id(x1477, at1478)?;
            }
            "auth_epoch" => {
                refuse(!(is_integer(x1477)), at1478, "not integer")?;
                refuse(below(x1477, 0), at1478, "below 0")?;
            }
            "network_ceiling" => {
                check_network_policy_reference(x1477, at1478)?;
            }
            "revoked" => {
                refuse(!(x1477.is_boolean()), at1478, "not boolean")?;
            }
            "quota_mode" => {
                check_quota_mode(x1477, at1478)?;
            }
            "quota_limit" => {
                refuse(!(is_integer(x1477)), at1478, "not integer")?;
                refuse(below(x1477, 0), at1478, "below 0")?;
            }
            "quota_margin" => {
                refuse(!(is_integer(x1477)), at1478, "not integer")?;
                refuse(below(x1477, 0), at1478, "below 0")?;
            }
            "redis_degrade" => {
                check_redis_degrade_mode(x1477, at1478)?;
            }
            "local_bucket_capacity" => {
                refuse(!(is_integer(x1477)), at1478, "not integer")?;
                refuse(below(x1477, 0), at1478, "below 0")?;
            }
            "local_refill_per_second" => {
                refuse(!(x1477.is_number()), at1478, "not number")?;
                refuse(below(x1477, 0), at1478, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x1477, at1478)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x1477)), at1478, "not integer")?;
                refuse(below(x1477, 0), at1478, "below 0")?;
            }
            "artifact_sharing" => {
                check_artifact_sharing(x1477, at1478)?;
            }
            "fork_max" => {
                refuse(!(is_integer(x1477)), at1478, "not integer")?;
                refuse(below(x1477, 1), at1478, "below 1")?;
            }
            "sandbox_vcpus_max" => {
                refuse(!(is_integer(x1477)), at1478, "not integer")?;
                refuse(below(x1477, 1), at1478, "below 1")?;
            }
            "sandbox_mem_mib_max" => {
                refuse(!(is_integer(x1477)), at1478, "not integer")?;
                refuse(below(x1477, 1), at1478, "below 1")?;
            }
            "default_class" => {
                check_sandbox_class(x1477, at1478)?;
            }
            "max_class" => {
                check_sandbox_class(x1477, at1478)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x1477, at1478)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x1477, at1478)?;
            }
            "virt" => {
                check_tenant_virt(x1477, at1478)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1477, at1478)?;
            }
            "config_revision" => {
                refuse(!(is_integer(x1477)), at1478, "not integer")?;
                refuse(below(x1477, 1), at1478, "below 1")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1477)), at1478, "not integer")?;
            }
            _ => {
                return at1478.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_policy_snapshot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "epoch"), at, "missing field epoch")?;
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
    for (k1479, x1480) in v.as_object().into_iter().flatten() {
        let at1481 = &At::Key(at, k1479);
        match k1479.as_str() {
            "epoch" => {
                check_feed_epoch(x1480, at1481)?;
            }
            "revision" => {
                refuse(!(is_integer(x1480)), at1481, "not integer")?;
                refuse(below(x1480, 0), at1481, "below 0")?;
            }
            "template_generation" => {
                refuse(!(is_integer(x1480)), at1481, "not integer")?;
                refuse(below(x1480, 0), at1481, "below 0")?;
            }
            "policies" => {
                refuse(!(x1480.is_array()), at1481, "not array")?;
                for (i, x1482) in x1480.as_array().into_iter().flatten().enumerate() {
                    let at1483 = &At::Index(at1481, i);
                    check_tenant_policy(x1482, at1483)?;
                }
            }
            "warm_profiles" => {
                refuse(!(x1480.is_array()), at1481, "not array")?;
                for (i, x1484) in x1480.as_array().into_iter().flatten().enumerate() {
                    let at1485 = &At::Index(at1481, i);
                    check_store_warm_profile(x1484, at1485)?;
                }
            }
            "warm_templates" => {
                refuse(!(x1480.is_array()), at1481, "not array")?;
                for (i, x1486) in x1480.as_array().into_iter().flatten().enumerate() {
                    let at1487 = &At::Index(at1481, i);
                    check_warm_template_view(x1486, at1487)?;
                }
            }
            _ => {
                return at1481.fail("unknown field");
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
    for (k1488, x1489) in v.as_object().into_iter().flatten() {
        let at1490 = &At::Key(at, k1488);
        match k1488.as_str() {
            "tenant_id" => {
                check_tenant_id(x1489, at1490)?;
            }
            "name" => {
                check_tenant_name(x1489, at1490)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1489)), at1490, "not integer")?;
            }
            _ => {
                return at1490.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_registration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k1491, x1492) in v.as_object().into_iter().flatten() {
        let at1493 = &At::Key(at, k1491);
        match k1491.as_str() {
            "name" => {
                check_tenant_name(x1492, at1493)?;
            }
            _ => {
                return at1493.fail("unknown field");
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
    for (k1494, x1495) in v.as_object().into_iter().flatten() {
        let at1496 = &At::Key(at, k1494);
        match k1494.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x1495) || x1495.is_null()),
                    at1496,
                    "not integer or null",
                )?;
                refuse(below(x1495, 1), at1496, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x1495) || x1495.is_null()),
                    at1496,
                    "not integer or null",
                )?;
                refuse(below(x1495, 1), at1496, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x1495)), at1496, "not integer")?;
                refuse(below(x1495, 1), at1496, "below 1")?;
                refuse(above(x1495, 3600), at1496, "above 3600")?;
            }
            _ => {
                return at1496.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_build_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1497, x1498) in v.as_object().into_iter().flatten() {
        let at1499 = &At::Key(at, k1497);
        match k1497.as_str() {
            "request" => {
                check_node_toolkit_build_request(x1498, at1499)?;
            }
            "sealed_source" => {
                check_sealed_toolkit_source(x1498, at1499)?;
            }
            _ => {
                return at1499.fail("unknown field");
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
        !fits(&RE_26, v),
        at,
        "does not match ^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$",
    )?;
    Ok(())
}

fn check_toolkit_hosts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "hosts"), at, "missing field hosts")?;
    for (k1500, x1501) in v.as_object().into_iter().flatten() {
        let at1502 = &At::Key(at, k1500);
        match k1500.as_str() {
            "hosts" => {
                refuse(!(x1501.is_array()), at1502, "not array")?;
                refuse(items_above(x1501, 256), at1502, "more than 256 items")?;
                refuse(!unique(x1501), at1502, "items repeat")?;
                for (i, x1503) in x1501.as_array().into_iter().flatten().enumerate() {
                    let at1504 = &At::Index(at1502, i);
                    check_toolkit_host(x1503, at1504)?;
                }
            }
            _ => {
                return at1502.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_push_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1505, x1506) in v.as_object().into_iter().flatten() {
        let at1507 = &At::Key(at, k1505);
        match k1505.as_str() {
            "tenant_id" => {
                check_tenant_id(x1506, at1507)?;
            }
            "pushed" => {
                refuse(!(x1506.is_boolean()), at1507, "not boolean")?;
            }
            _ => {
                return at1507.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_ready_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "lease_fence"), at, "missing field lease_fence")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "origin_id"), at, "missing field origin_id")?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    for (k1508, x1509) in v.as_object().into_iter().flatten() {
        let at1510 = &At::Key(at, k1508);
        match k1508.as_str() {
            "operation_id" => {
                check_operation_id(x1509, at1510)?;
            }
            "holder" => {
                refuse(!(x1509.is_string()), at1510, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x1509)), at1510, "not integer")?;
                refuse(below(x1509, 1), at1510, "below 1")?;
            }
            "digest" => {
                check_node_image_digest(x1509, at1510)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1509)), at1510, "not integer")?;
                refuse(below(x1509, 1), at1510, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x1509, at1510)?;
            }
            "origin" => {
                refuse(!(x1509.is_string()), at1510, "not string")?;
                refuse(chars_below(x1509, 1), at1510, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1509, 256),
                    at1510,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1510.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1511, x1512) in v.as_object().into_iter().flatten() {
        let at1513 = &At::Key(at, k1511);
        match k1511.as_str() {
            "description" => {
                refuse(!(x1512.is_string()), at1513, "not string")?;
                refuse(
                    chars_above(x1512, 1024),
                    at1513,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1512, at1513)?;
            }
            "pushed" => {
                refuse(!(x1512.is_boolean()), at1513, "not boolean")?;
            }
            _ => {
                return at1513.fail("unknown field");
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
    for (k1514, x1515) in v.as_object().into_iter().flatten() {
        let at1516 = &At::Key(at, k1514);
        match k1514.as_str() {
            "system" => {
                refuse(!(x1515.is_string()), at1516, "not string")?;
                refuse(
                    !(matches!(x1515.as_str(), Some("linux" | "windows" | "macos"))),
                    at1516,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1515.is_string()), at1516, "not string")?;
                refuse(
                    !(matches!(x1515.as_str(), Some("x86_64" | "aarch64"))),
                    at1516,
                    "not a value of the enumeration",
                )?;
            }
            "flavor" => {
                refuse(!(x1515.is_string()), at1516, "not string")?;
                refuse(
                    !(matches!(x1515.as_str(), Some("plain" | "envd" | "agent"))),
                    at1516,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1515, at1516)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1515)), at1516, "not integer")?;
                refuse(below(x1515, 1), at1516, "below 1")?;
            }
            "format" => {
                refuse(!(x1515.is_string()), at1516, "not string")?;
                refuse(
                    !(matches!(x1515.as_str(), Some("tools-erofs" | "agent-disk-fat32"))),
                    at1516,
                    "not a value of the enumeration",
                )?;
            }
            "tools_version" => {
                refuse(!(x1515.is_string()), at1516, "not string")?;
                refuse(
                    !fits(&RE_5, x1515),
                    at1516,
                    "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
                )?;
            }
            "agent_wire" => {
                check_agent_wire(x1515, at1516)?;
            }
            "envd_version" => {
                check_envd_version(x1515, at1516)?;
            }
            "sentry_revision" => {
                refuse(!(is_integer(x1515)), at1516, "not integer")?;
                refuse(below(x1515, 1), at1516, "below 1")?;
            }
            "copy" => {
                refuse(!(x1515.is_string()), at1516, "not string")?;
                refuse(!fits(&RE_4, x1515), at1516, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1516.fail("unknown field");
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
    for (k1517, x1518) in v.as_object().into_iter().flatten() {
        let at1519 = &At::Key(at, k1517);
        match k1517.as_str() {
            "architecture" => {
                refuse(!(x1518.is_string()), at1519, "not string")?;
                refuse(
                    !(matches!(x1518.as_str(), Some("x86_64" | "aarch64"))),
                    at1519,
                    "not a value of the enumeration",
                )?;
            }
            "backend" => {
                refuse(!(x1518.is_string()), at1519, "not string")?;
                refuse(
                    !(matches!(x1518.as_str(), Some("firecracker" | "cloud-hv"))),
                    at1519,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1518, at1519)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1518)), at1519, "not integer")?;
                refuse(below(x1518, 1), at1519, "below 1")?;
            }
            "release" => {
                refuse(!(x1518.is_string()), at1519, "not string")?;
                refuse(chars_below(x1518, 1), at1519, "shorter than 1 characters")?;
                refuse(chars_above(x1518, 64), at1519, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_27, x1518),
                    at1519,
                    "does not match ^[0-9A-Za-z._+-]+$",
                )?;
            }
            "switcher_revision" => {
                refuse(!(is_integer(x1518)), at1519, "not integer")?;
                refuse(below(x1518, 1), at1519, "below 1")?;
            }
            "copy" => {
                refuse(!(x1518.is_string()), at1519, "not string")?;
                refuse(!fits(&RE_4, x1518), at1519, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1519.fail("unknown field");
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
    for (k1520, x1521) in v.as_object().into_iter().flatten() {
        let at1522 = &At::Key(at, k1520);
        match k1520.as_str() {
            "name" => {
                check_tools_release_name(x1521, at1522)?;
            }
            "state" => {
                check_tools_release_state(x1521, at1522)?;
            }
            "images" => {
                refuse(!(x1521.is_array()), at1522, "not array")?;
                refuse(items_below(x1521, 1), at1522, "fewer than 1 items")?;
                refuse(items_above(x1521, 16), at1522, "more than 16 items")?;
                for (i, x1523) in x1521.as_array().into_iter().flatten().enumerate() {
                    let at1524 = &At::Index(at1522, i);
                    check_tools_image(x1523, at1524)?;
                }
            }
            "kernels" => {
                refuse(!(x1521.is_array()), at1522, "not array")?;
                refuse(items_above(x1521, 8), at1522, "more than 8 items")?;
                for (i, x1525) in x1521.as_array().into_iter().flatten().enumerate() {
                    let at1526 = &At::Index(at1522, i);
                    check_tools_kernel(x1525, at1526)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x1521)), at1522, "not integer")?;
            }
            "activated" => {
                refuse(!(is_integer(x1521)), at1522, "not integer")?;
                refuse(below(x1521, 1), at1522, "below 1")?;
            }
            _ => {
                return at1522.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tools_release_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_28, v),
        at,
        "does not match ^[a-z0-9][a-z0-9._-]{0,63}$",
    )?;
    Ok(())
}

fn check_tools_release_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "images"), at, "missing field images")?;
    for (k1527, x1528) in v.as_object().into_iter().flatten() {
        let at1529 = &At::Key(at, k1527);
        match k1527.as_str() {
            "origin_id" => {
                check_origin_id(x1528, at1529)?;
            }
            "images" => {
                refuse(!(x1528.is_array()), at1529, "not array")?;
                refuse(items_below(x1528, 1), at1529, "fewer than 1 items")?;
                refuse(items_above(x1528, 16), at1529, "more than 16 items")?;
                for (i, x1530) in x1528.as_array().into_iter().flatten().enumerate() {
                    let at1531 = &At::Index(at1529, i);
                    check_tools_image(x1530, at1531)?;
                }
            }
            "kernels" => {
                refuse(!(x1528.is_array()), at1529, "not array")?;
                refuse(items_above(x1528, 8), at1529, "more than 8 items")?;
                for (i, x1532) in x1528.as_array().into_iter().flatten().enumerate() {
                    let at1533 = &At::Index(at1529, i);
                    check_tools_kernel(x1532, at1533)?;
                }
            }
            _ => {
                return at1529.fail("unknown field");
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
    for (k1534, x1535) in v.as_object().into_iter().flatten() {
        let at1536 = &At::Key(at, k1534);
        match k1534.as_str() {
            "releases" => {
                refuse(!(x1535.is_array()), at1536, "not array")?;
                refuse(items_above(x1535, 4096), at1536, "more than 4096 items")?;
                for (i, x1537) in x1535.as_array().into_iter().flatten().enumerate() {
                    let at1538 = &At::Index(at1536, i);
                    check_tools_release(x1537, at1538)?;
                }
            }
            _ => {
                return at1536.fail("unknown field");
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
    for (k1539, x1540) in v.as_object().into_iter().flatten() {
        let at1541 = &At::Key(at, k1539);
        match k1539.as_str() {
            "operation_id" => {
                refuse(!(x1540.is_string()), at1541, "not string")?;
                refuse(!fits(&RE_4, x1540), at1541, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1540.is_string()), at1541, "not string")?;
                refuse(!fits(&RE_4, x1540), at1541, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1540)), at1541, "not integer")?;
                refuse(below(x1540, 0), at1541, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x1540, at1541)?;
            }
            "env" => {
                refuse(!(x1540.is_object()), at1541, "not object")?;
                refuse(fields_above(x1540, 128), at1541, "more than 128 fields")?;
                for (k1542, x1543) in x1540.as_object().into_iter().flatten() {
                    let at1544 = &At::Key(at1541, k1542);
                    refuse(!(x1543.is_string()), at1544, "not string")?;
                    refuse(
                        chars_above(x1543, 32768),
                        at1544,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "remove" => {
                refuse(!(x1540.is_array()), at1541, "not array")?;
                refuse(items_above(x1540, 128), at1541, "more than 128 items")?;
                refuse(!unique(x1540), at1541, "items repeat")?;
                for (i, x1545) in x1540.as_array().into_iter().flatten().enumerate() {
                    let at1546 = &At::Index(at1541, i);
                    refuse(!(x1545.is_string()), at1546, "not string")?;
                    refuse(
                        chars_above(x1545, 256),
                        at1546,
                        "longer than 256 characters",
                    )?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x1540)), at1541, "not integer")?;
                refuse(below(x1540, 0), at1541, "below 0")?;
                refuse(above(x1540, 4294967294), at1541, "above 4294967294")?;
            }
            _ => {
                return at1541.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k1547, x1548) in v.as_object().into_iter().flatten() {
        let at1549 = &At::Key(at, k1547);
        match k1547.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x1548)), at1549, "not integer")?;
                refuse(below(x1548, 1), at1549, "below 1")?;
                refuse(above(x1548, 32), at1549, "above 32")?;
            }
            _ => {
                return at1549.fail("unknown field");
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
    for (k1550, x1551) in v.as_object().into_iter().flatten() {
        let at1552 = &At::Key(at, k1550);
        match k1550.as_str() {
            "tenant_id" => {
                check_tenant_id(x1551, at1552)?;
            }
            "operation_id" => {
                check_operation_id(x1551, at1552)?;
            }
            "source" => {
                check_warm_source(x1551, at1552)?;
            }
            "key" => {
                check_warm_key(x1551, at1552)?;
            }
            _ => {
                return at1552.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_created(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k1553, x1554) in v.as_object().into_iter().flatten() {
        let at1555 = &At::Key(at, k1553);
        match k1553.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1554, at1555)?;
            }
            _ => {
                return at1555.fail("unknown field");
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
    for (k1556, x1557) in v.as_object().into_iter().flatten() {
        let at1558 = &At::Key(at, k1556);
        match k1556.as_str() {
            "reason" => {
                refuse(!(x1557.is_string()), at1558, "not string")?;
                refuse(
                    !(matches!(
                        x1557.as_str(),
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
                    at1558,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x1557.is_string()), at1558, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x1557)), at1558, "not integer")?;
            }
            _ => {
                return at1558.fail("unknown field");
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
        !fits(&RE_29, v),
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
    for (k1559, x1560) in v.as_object().into_iter().flatten() {
        let at1561 = &At::Key(at, k1559);
        match k1559.as_str() {
            "state" => {
                check_warm_resolution_state(x1560, at1561)?;
            }
            "key" => {
                let matched = usize::from(check_warm_key(x1560, at1561).is_ok())
                    + usize::from(x1560.is_null());
                refuse(
                    matched != 1,
                    at1561,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x1560.is_string()), at1561, "not string")?;
            }
            _ => {
                return at1561.fail("unknown field");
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
    for (k1562, x1563) in v.as_object().into_iter().flatten() {
        let at1564 = &At::Key(at, k1562);
        match k1562.as_str() {
            "tenant_id" => {
                check_tenant_id(x1563, at1564)?;
            }
            "source" => {
                check_warm_source(x1563, at1564)?;
            }
            _ => {
                return at1564.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k1565, x1566) in v.as_object().into_iter().flatten() {
        let at1567 = &At::Key(at, k1565);
        match k1565.as_str() {
            "kind" => {
                refuse(!(x1566.is_string()), at1567, "not string")?;
                refuse(
                    !(matches!(x1566.as_str(), Some("restore"))),
                    at1567,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x1566.is_string()), at1567, "not string")?;
                refuse(chars_below(x1566, 1), at1567, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1566, 256),
                    at1567,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1567.fail("unknown field");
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
    for (k1568, x1569) in v.as_object().into_iter().flatten() {
        let at1570 = &At::Key(at, k1568);
        match k1568.as_str() {
            "tenant_id" => {
                check_tenant_id(x1569, at1570)?;
            }
            "sandbox_ids" => {
                refuse(!(x1569.is_array()), at1570, "not array")?;
                refuse(items_below(x1569, 1), at1570, "fewer than 1 items")?;
                refuse(items_above(x1569, 64), at1570, "more than 64 items")?;
                refuse(!unique(x1569), at1570, "items repeat")?;
                for (i, x1571) in x1569.as_array().into_iter().flatten().enumerate() {
                    let at1572 = &At::Index(at1570, i);
                    check_sandbox_id(x1571, at1572)?;
                }
            }
            _ => {
                return at1570.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_kill_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1573, x1574) in v.as_object().into_iter().flatten() {
        let at1575 = &At::Key(at, k1573);
        match k1573.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1574, at1575)?;
            }
            "outcome" => {
                check_warm_stock_kill_outcome(x1574, at1575)?;
            }
            _ => {
                return at1575.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_killed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "results"), at, "missing field results")?;
    for (k1576, x1577) in v.as_object().into_iter().flatten() {
        let at1578 = &At::Key(at, k1576);
        match k1576.as_str() {
            "results" => {
                refuse(!(x1577.is_array()), at1578, "not array")?;
                for (i, x1579) in x1577.as_array().into_iter().flatten().enumerate() {
                    let at1580 = &At::Index(at1578, i);
                    check_warm_stock_kill_result(x1579, at1580)?;
                }
            }
            _ => {
                return at1578.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1581, x1582) in v.as_object().into_iter().flatten() {
        let at1583 = &At::Key(at, k1581);
        match k1581.as_str() {
            "sandboxes" => {
                refuse(!(x1582.is_array()), at1583, "not array")?;
                refuse(items_above(x1582, 1024), at1583, "more than 1024 items")?;
                for (i, x1584) in x1582.as_array().into_iter().flatten().enumerate() {
                    let at1585 = &At::Index(at1583, i);
                    check_warm_stock_listed(x1584, at1585)?;
                }
            }
            "truncated" => {
                refuse(!(x1582.is_boolean()), at1583, "not boolean")?;
            }
            _ => {
                return at1583.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1586, x1587) in v.as_object().into_iter().flatten() {
        let at1588 = &At::Key(at, k1586);
        match k1586.as_str() {
            "tenant_id" => {
                check_tenant_id(x1587, at1588)?;
            }
            "key" => {
                check_warm_key(x1587, at1588)?;
            }
            _ => {
                return at1588.fail("unknown field");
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
    for (k1589, x1590) in v.as_object().into_iter().flatten() {
        let at1591 = &At::Key(at, k1589);
        match k1589.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1590, at1591)?;
            }
            "node" => {
                check_node_id(x1590, at1591)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x1590)), at1591, "not integer")?;
                refuse(below(x1590, 0), at1591, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x1590.is_boolean()), at1591, "not boolean")?;
            }
            _ => {
                return at1591.fail("unknown field");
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
    for (k1592, x1593) in v.as_object().into_iter().flatten() {
        let at1594 = &At::Key(at, k1592);
        match k1592.as_str() {
            "tenant_id" => {
                check_tenant_id(x1593, at1594)?;
            }
            "template" => {
                refuse(!(x1593.is_string()), at1594, "not string")?;
                refuse(chars_below(x1593, 1), at1594, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1593, 256),
                    at1594,
                    "longer than 256 characters",
                )?;
            }
            "kind" => {
                check_warm_template_kind(x1593, at1594)?;
            }
            "record" => {
                let matched = usize::from(check_store_template_record(x1593, at1594).is_ok())
                    + usize::from(x1593.is_null());
                refuse(
                    matched != 1,
                    at1594,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1594.fail("unknown field");
            }
        }
    }
    Ok(())
}
